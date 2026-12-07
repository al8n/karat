//! The layers for arrays of limbs, written once for every limb type.
//!
//! `limb_layer!` generates, in the module that invokes it, the lower layer for `[Limb; N]`, which
//! reads the array as an unsigned integer, or the upper layer, which reads it as two's complement.
//! `B` denotes the number of bits of a limb, `Limb::BITS`.
//!
//! The lower layer takes, as paths to functions, the three operations that it does not compute
//! from limbs alone:
//!
//! - `carrying_mul_add(a, b, carry, add)` returns `a * b + carry + add` as two limbs, the low one
//!   first. It is at most `2^(2B) - 1`, so it does not overflow.
//! - `div_rem_wide(high, low, divisor)` returns the quotient and the remainder of
//!   `high * 2^B + low` by `divisor`. It requires `high < divisor`, so that the quotient fits a
//!   limb, and fails on a zero divisor as native division does.
//! - `reciprocal(d)` returns `(2^(2B) - 1) / d - 2^B` for a `d` whose top bit is set: the factor by
//!   which the layer divides by `d` with products, after Möller and Granlund, "Improved division by
//!   invariant integers" (2011).
//!
//! Everything else uses the methods of the limb type. The upper layer takes the signed integer of
//! `B` bits and the module of the lower layer for the same limb type.

/// Generates the lower layer (`unsigned`) or the upper layer (`signed`) for arrays of one limb
/// type in the module that invokes it, as the module documentation describes.
macro_rules! limb_layer {
  (
    unsigned limb: $limb:ident,
    carrying_mul_add: $carrying_mul_add:path,
    div_rem_wide: $div_rem_wide:path,
    reciprocal: $reciprocal:path
  ) => {
    use ::core::{cmp::Ordering, num::ParseIntError};

    use $crate::{
      FromFloatError,
      int::{
        float::{self, FloatFormat, Rounded},
        order, parse_errors, slice,
      },
      layout::Work,
      rounding::{self, RoundingMode},
    };

    /// The type of a limb: an unsigned integer of `B` bits.
    type Limb = $limb;

    /// The exponent of `TEN_POW`: one limb operation scales by at most this many decimal digits.
    const MAX_STEP: u32 = Limb::MAX.ilog10();

    /// `10^MAX_STEP`, the largest power of ten in a limb.
    const TEN_POW: Limb = Limb::pow(10, MAX_STEP);

    /// The most decimal digits that one limb adds to a value: `2^B` is not a power of ten, so it is
    /// below `10^(MAX_STEP + 1)`.
    pub(crate) const DIGITS_PER_LIMB: usize = MAX_STEP as usize + 1;

    /// The powers of ten that a limb holds, as `div_rem_limb_by` takes a divisor: at index `k - 1`,
    /// for each `k` from 1 to `MAX_STEP`, `10^k` shifted left until its top bit is set, the shift,
    /// and the reciprocal of the shifted power. A division by one of them computes no reciprocal.
    const POW10_RECIPROCALS: [(Limb, u32, Limb); MAX_STEP as usize] = {
      let mut table = [(0, 0, 0); MAX_STEP as usize];
      let mut k = 0;
      while k < MAX_STEP {
        let power = Limb::pow(10, k + 1);
        let shift = power.leading_zeros();
        let d = power << shift;
        table[k as usize] = (d, shift, $reciprocal(d));
        k += 1;
      }
      table
    };

    /// The lengths, in limbs, from which each kernel takes its faster form: starting values for
    /// the benchmarks to tune. The tests pass smaller ones, so that every level of every recursion
    /// runs on operands of a few limbs.
    #[derive(Clone, Copy)]
    pub(crate) struct Thresholds {
      pub(crate) karatsuba: usize,
      pub(crate) square_karatsuba: usize,
      pub(crate) low_product: usize,
      pub(crate) toom4: usize,
      pub(crate) square_toom4: usize,
      pub(crate) toom3: usize,
      pub(crate) square_toom3: usize,
      pub(crate) division_halves: usize,
      pub(crate) hensel_halves: usize,
      /// The modulus's length, in limbs, from which a Montgomery power reduces by the whole
      /// inverse of the modulus rather than by rows of one limb.
      pub(crate) whole_inverse: usize,
      /// Operand length, in limbs, from which `gcd` reduces prefixes by recursive half-GCD steps.
      pub(crate) gcd_long: usize,
      /// Operand length, in limbs, from which `extended_gcd` and `inv_mod` reduce prefixes and
      /// cosequences by recursive half-GCD steps.
      pub(crate) gcdext_long: usize,
      /// Prefix length, in limbs, from which `hgcd` splits recursively rather than looping on
      /// 128-bit prefix steps.
      pub(crate) hgcd: usize,
      /// Matrix entry length, in limbs, from which `2x2` cofactor matrix products use Strassen's
      /// seven-product schedule.
      pub(crate) matrix_strassen: usize,
    }

    /// The thresholds of this limb type: a limb of 128 bits costs four products of 64-bit limbs,
    /// so it takes half the limbs, the same bits, and a narrower limb the same limbs as one of 64
    /// bits.
    pub(crate) const THRESHOLDS: Thresholds = if Limb::BITS == 128 {
      Thresholds {
        karatsuba: 16,
        square_karatsuba: 22,
        low_product: 21,
        toom4: 139,
        square_toom4: 194,
        toom3: 48,
        square_toom3: 70,
        division_halves: 32,
        hensel_halves: 90,
        whole_inverse: 47,
        gcd_long: 329,
        gcdext_long: 283,
        hgcd: 74,
        matrix_strassen: 10,
      }
    } else {
      Thresholds {
        karatsuba: 32,
        square_karatsuba: 43,
        low_product: 41,
        toom4: 277,
        square_toom4: 388,
        toom3: 96,
        square_toom3: 139,
        division_halves: 64,
        hensel_halves: 180,
        whole_inverse: 94,
        gcd_long: 658,
        gcdext_long: 566,
        hgcd: 148,
        matrix_strassen: 19,
      }
    };

    /// Thresholds that keep every product and square on the basecase path without scratch.
    const PLAIN: Thresholds = Thresholds {
      karatsuba: usize::MAX,
      square_karatsuba: usize::MAX,
      low_product: usize::MAX,
      toom4: usize::MAX,
      square_toom4: usize::MAX,
      toom3: usize::MAX,
      square_toom3: usize::MAX,
      division_halves: usize::MAX,
      hensel_halves: usize::MAX,
      whole_inverse: usize::MAX,
      gcd_long: usize::MAX,
      gcdext_long: usize::MAX,
      hgcd: usize::MAX,
      matrix_strassen: usize::MAX,
    };

    /// One.
    pub(crate) const fn one<const N: usize>() -> [Limb; N] {
      let mut one = [0; N];
      one[0] = 1;
      one
    }

    /// Returns `true` if `lhs` and `rhs` are equal.
    pub(crate) const fn eq<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> bool {
      let mut i = 0;
      while i < N {
        if lhs[i] != rhs[i] {
          return false;
        }
        i += 1;
      }
      true
    }

    #[inline]
    pub(crate) const fn is_zero<const N: usize>(value: &[Limb; N]) -> bool {
      eq(value, &[0; N])
    }

    #[inline]
    pub(crate) const fn is_positive<const N: usize>(value: &[Limb; N]) -> bool {
      !is_zero(value)
    }

    /// Returns `true` if `value` is one, which no limbs hold.
    #[inline]
    pub(crate) const fn is_one<const N: usize>(value: &[Limb; N]) -> bool {
      // `one` needs a limb to set.
      N > 0 && eq(value, &one())
    }

    /// Compares the unsigned integers formed by the limbs below index `top`. Requires `top <= N`.
    pub(crate) const fn cmp_below<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      top: usize,
    ) -> Ordering {
      let mut i = top;
      while i > 0 {
        i -= 1;
        if lhs[i] != rhs[i] {
          return if lhs[i] < rhs[i] {
            Ordering::Less
          } else {
            Ordering::Greater
          };
        }
      }
      Ordering::Equal
    }

    /// Compares `lhs` and `rhs` from the most significant limb down.
    #[inline]
    pub(crate) const fn cmp<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> Ordering {
      cmp_below(lhs, rhs, N)
    }

    #[inline]
    pub(crate) const fn le<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> bool {
      !matches!(cmp(lhs, rhs), Ordering::Greater)
    }

    /// `lhs + rhs` modulo `2^(B * N)`, and whether the sum carried out of the top limb.
    pub(crate) const fn overflowing_add<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
    ) -> ([Limb; N], bool) {
      let mut sum = [0; N];
      let mut carry = false;
      let mut i = 0;
      while i < N {
        let (partial, first) = lhs[i].overflowing_add(rhs[i]);
        let (limb, second) = partial.overflowing_add(carry as Limb);
        sum[i] = limb;
        carry = first || second;
        i += 1;
      }
      (sum, carry)
    }

    /// `lhs + rhs`, or `None` if the sum carries out of the top limb.
    #[inline]
    pub(crate) const fn checked_add<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
    ) -> Option<[Limb; N]> {
      match overflowing_add(lhs, rhs) {
        (sum, false) => Some(sum),
        (_, true) => None,
      }
    }

    /// `lhs - rhs` modulo `2^(B * N)`, and whether the difference borrowed past the top limb.
    pub(crate) const fn overflowing_sub<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
    ) -> ([Limb; N], bool) {
      let mut difference = [0; N];
      let mut borrow = false;
      let mut i = 0;
      while i < N {
        let (partial, first) = lhs[i].overflowing_sub(rhs[i]);
        let (limb, second) = partial.overflowing_sub(borrow as Limb);
        difference[i] = limb;
        borrow = first || second;
        i += 1;
      }
      (difference, borrow)
    }

    /// `lhs - rhs`, or `None` if `rhs > lhs`.
    #[inline]
    pub(crate) const fn checked_sub<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
    ) -> Option<[Limb; N]> {
      match overflowing_sub(lhs, rhs) {
        (difference, false) => Some(difference),
        (_, true) => None,
      }
    }

    /// `value * factor + addend` modulo `2^(B * N)`, and the limb that carried out of the top limb.
    const fn mul_add_limb<const N: usize>(
      value: &[Limb; N],
      factor: Limb,
      addend: Limb,
    ) -> ([Limb; N], Limb) {
      let mut product = [0; N];
      let mut carry = addend;
      let mut i = 0;
      while i < N {
        (product[i], carry) = $carrying_mul_add(value[i], factor, carry, 0);
        i += 1;
      }
      (product, carry)
    }

    /// The index of the most significant nonzero limb, or `None` for zero.
    const fn top_limb<const N: usize>(value: &[Limb; N]) -> Option<usize> {
      let mut i = N;
      while i > 0 {
        i -= 1;
        if value[i] != 0 {
          return Some(i);
        }
      }
      None
    }

    /// The number of limbs up to the most significant nonzero one, which is 0 for zero.
    pub(crate) const fn significant_limbs<const N: usize>(value: &[Limb; N]) -> usize {
      match top_limb(value) {
        Some(i) => i + 1,
        None => 0,
      }
    }

    /// The larger of `a` and `b`: `Ord::max` is not `const`.
    pub(crate) const fn larger(a: usize, b: usize) -> usize {
      if a > b { a } else { b }
    }

    /// The smaller of `a` and `b`: `Ord::min` is not `const`.
    pub(crate) const fn smaller(a: usize, b: usize) -> usize {
      if a < b { a } else { b }
    }

    /// The `len` limbs of `slice` from index `at`.
    const fn part(slice: &[Limb], at: usize, len: usize) -> &[Limb] {
      slice.split_at(at).1.split_at(len).0
    }

    /// The `len` limbs of `slice` from index `at`, to write.
    const fn part_mut(slice: &mut [Limb], at: usize, len: usize) -> &mut [Limb] {
      slice.split_at_mut(at).1.split_at_mut(len).0
    }

    /// `acc += x` over their common length, equal; the carry out.
    pub(crate) const fn add_n(acc: &mut [Limb], x: &[Limb]) -> bool {
      debug_assert!(acc.len() == x.len(), "operands differ in length");
      let mut carry = false;
      let mut i = 0;
      while i < x.len() {
        let (partial, first) = acc[i].overflowing_add(x[i]);
        let (limb, second) = partial.overflowing_add(carry as Limb);
        acc[i] = limb;
        carry = first || second;
        i += 1;
      }
      carry
    }

    /// `r = a + b`, `a` as long as `r` and `b` no longer; the carry out.
    const fn add_sum(r: &mut [Limb], a: &[Limb], b: &[Limb]) -> bool {
      debug_assert!(
        a.len() == r.len() && b.len() <= a.len(),
        "invalid slice lengths"
      );
      let mut carry = false;
      let mut i = 0;
      while i < b.len() {
        let (partial, first) = a[i].overflowing_add(b[i]);
        let (limb, second) = partial.overflowing_add(carry as Limb);
        r[i] = limb;
        carry = first || second;
        i += 1;
      }
      while i < r.len() {
        let (limb, next) = a[i].overflowing_add(carry as Limb);
        r[i] = limb;
        carry = next;
        i += 1;
      }
      carry
    }

    /// `acc += x`, the carry through the rest of `acc`; the carry out of `acc`.
    const fn add_assign(acc: &mut [Limb], x: &[Limb]) -> bool {
      debug_assert!(x.len() <= acc.len(), "addend longer than accumulator");
      let mut carry = false;
      let mut i = 0;
      while i < x.len() {
        let (partial, first) = acc[i].overflowing_add(x[i]);
        let (limb, second) = partial.overflowing_add(carry as Limb);
        acc[i] = limb;
        carry = first || second;
        i += 1;
      }
      while i < acc.len() && carry {
        let (limb, next) = acc[i].overflowing_add(1);
        acc[i] = limb;
        carry = next;
        i += 1;
      }
      carry
    }

    /// `acc -= x`, the borrow through the rest of `acc`; the borrow out of `acc`.
    pub(crate) const fn sub_assign(acc: &mut [Limb], x: &[Limb]) -> bool {
      debug_assert!(x.len() <= acc.len(), "subtrahend longer than accumulator");
      let mut borrow = false;
      let mut i = 0;
      while i < x.len() {
        let (partial, first) = acc[i].overflowing_sub(x[i]);
        let (limb, second) = partial.overflowing_sub(borrow as Limb);
        acc[i] = limb;
        borrow = first || second;
        i += 1;
      }
      while i < acc.len() && borrow {
        let (limb, next) = acc[i].overflowing_sub(1);
        acc[i] = limb;
        borrow = next;
        i += 1;
      }
      borrow
    }

    /// `r = |a - b|`, `a` as long as `r` and `b` no longer; whether `a < b`.
    const fn diff_abs(r: &mut [Limb], a: &[Limb], b: &[Limb]) -> bool {
      debug_assert!(
        a.len() == r.len() && b.len() <= a.len(),
        "invalid slice lengths"
      );
      let mut less = false;
      let mut i = a.len();
      while i > 0 {
        i -= 1;
        let y = if i < b.len() { b[i] } else { 0 };
        if a[i] != y {
          less = a[i] < y;
          break;
        }
      }
      let mut borrow = false;
      i = 0;
      while i < r.len() {
        let y = if i < b.len() { b[i] } else { 0 };
        let (left, right) = if less { (y, a[i]) } else { (a[i], y) };
        let (partial, first) = left.overflowing_sub(right);
        let (limb, second) = partial.overflowing_sub(borrow as Limb);
        r[i] = limb;
        borrow = first || second;
        i += 1;
      }
      debug_assert!(!borrow, "the difference borrowed past the top");
      less
    }

    /// `r = x * m` over their common length, equal; the carry limb.
    const fn mul_limb(r: &mut [Limb], x: &[Limb], m: Limb) -> Limb {
      debug_assert!(r.len() == x.len(), "operands differ in length");
      let mut carry: Limb = 0;
      let mut i = 0;
      while i < x.len() {
        (r[i], carry) = $carrying_mul_add(x[i], m, carry, 0);
        i += 1;
      }
      carry
    }

    /// `acc += x * m` over their common length, equal; the carry limb.
    const fn mul_limb_add(acc: &mut [Limb], x: &[Limb], m: Limb) -> Limb {
      debug_assert!(acc.len() == x.len(), "operands differ in length");
      let mut carry: Limb = 0;
      let mut i = 0;
      while i < x.len() {
        (acc[i], carry) = $carrying_mul_add(x[i], m, carry, acc[i]);
        i += 1;
      }
      carry
    }

    /// `acc += c`, the carry through `acc`; the carry out.
    const fn increment(acc: &mut [Limb], c: Limb) -> bool {
      if c == 0 {
        false
      } else {
        add_assign(acc, &[c])
      }
    }

    /// `rp = ap * bp` by schoolbook rows over slices, writing every limb of `rp`. Requires
    /// `ap.len() >= bp.len() >= 1` and `rp.len() == ap.len() + bp.len()`.
    const fn multiply_basecase(rp: &mut [Limb], ap: &[Limb], bp: &[Limb]) {
      let (an, bn) = (ap.len(), bp.len());
      debug_assert!(
        an >= bn && bn >= 1 && rp.len() == an + bn,
        "invalid basecase lengths"
      );
      let carry = mul_limb(rp.split_at_mut(an).0, ap, bp[0]);
      rp[an] = carry;
      let mut j = 1;
      while j < bn {
        let carry = mul_limb_add(part_mut(rp, j, an), ap, bp[j]);
        rp[an + j] = carry;
        j += 1;
      }
    }

    /// Interpolates a Karatsuba product in place in `rp[..2 * n + st]`, which holds `v0` in
    /// `..2 * n` and `vinf` in `2 * n..2 * n + st`, with `vm1` of `2 * n` limbs and its sign
    /// `negative` (GMP's `toom22`).
    const fn interpolate_karatsuba(
      rp: &mut [Limb],
      vm1: &[Limb],
      n: usize,
      st: usize,
      negative: bool,
    ) {
      let (rp_lo, rp_hi) = rp.split_at_mut(2 * n);
      let mut cy = add_n(rp_hi.split_at_mut(n).0, part(rp_lo, n, n)) as i32;
      let (r0, r1) = rp_lo.split_at_mut(n);
      let (r2, r3) = rp_hi.split_at_mut(n);
      let cy2 = cy + add_sum(r1, r2, r0) as i32;
      cy += add_assign(r2, r3) as i32;
      if negative {
        cy += add_n(part_mut(rp, n, 2 * n), vm1) as i32;
      } else {
        cy -= sub_assign(part_mut(rp, n, 2 * n), vm1) as i32;
        if cy < 0 {
          let carried = increment(part_mut(rp, 2 * n, n), cy2 as Limb);
          debug_assert!(cy2 == 1 && carried, "borrow mismatch in Karatsuba");
          return;
        }
      }
      increment(part_mut(rp, 2 * n, st), cy2 as Limb);
      if st > n {
        increment(part_mut(rp, 3 * n, st - n), cy as Limb);
      } else {
        debug_assert!(cy == 0, "unexpected carry in Karatsuba");
      }
    }

    /// `rp = ap * bp` by Karatsuba's algorithm (GMP's `mpn_toom22_mul`). Requires
    /// `ap.len() >= bp.len() > ap.len().div_ceil(2)`, `rp.len() == ap.len() + bp.len()`, and
    /// `scratch` holding at least `multiply_need(ap.len(), bp.len(), t)` limbs.
    const fn karatsuba(
      rp: &mut [Limb],
      ap: &[Limb],
      bp: &[Limb],
      scratch: &mut [Limb],
      t: Thresholds,
    ) {
      let (an, bn) = (ap.len(), bp.len());
      let n = an - an / 2;
      let s = an / 2;
      let tb = bn - n;
      debug_assert!(tb > 0 && tb <= s, "Karatsuba requires bn > ceil(an / 2)");
      let (a0, a1) = ap.split_at(n);
      let (b0, b1) = bp.split_at(n);
      let (r_low, r_high) = rp.split_at_mut(n);
      let negative = diff_abs(r_low, a0, a1) != diff_abs(r_high.split_at_mut(n).0, b0, b1);
      let (vm1, rest) = scratch.split_at_mut(2 * n);
      multiply(vm1, part(rp, 0, n), part(rp, n, n), rest, t);
      multiply(part_mut(rp, 2 * n, s + tb), a1, b1, rest, t);
      multiply(part_mut(rp, 0, 2 * n), a0, b0, rest, t);
      interpolate_karatsuba(rp, vm1, n, s + tb, negative);
    }

    /// `rp = ap * bp` for `bp.len() <= ap.len().div_ceil(2)` by multiplying `bp` by pieces of
    /// `ap`. Requires `ap.len() >= bp.len() >= 1`, `rp.len() == ap.len() + bp.len()`, and
    /// `scratch` holding at least `multiply_need(ap.len(), bp.len(), t)` limbs.
    const fn multiply_pieces(
      rp: &mut [Limb],
      ap: &[Limb],
      bp: &[Limb],
      scratch: &mut [Limb],
      t: Thresholds,
    ) {
      let (an, bn) = (ap.len(), bp.len());
      multiply(rp.split_at_mut(2 * bn).0, ap.split_at(bn).0, bp, scratch, t);
      let mut off = bn;
      while off < an {
        let ln = smaller(bn, an - off);
        let (prod, rest) = scratch.split_at_mut(ln + bn);
        multiply(prod, bp, part(ap, off, ln), rest, t);
        let top = part_mut(rp, off + bn, ln);
        let mut i = 0;
        while i < ln {
          top[i] = prod[bn + i];
          i += 1;
        }
        let carry = add_assign(part_mut(rp, off, bn + ln), prod.split_at(bn).0);
        debug_assert!(!carry, "piecewise multiplication overflowed");
        off += bn;
      }
    }

    /// `rp = ap * bp`. Requires `ap.len() >= 1`, `bp.len() >= 1`, `rp.len() == ap.len() + bp.len()`
    /// and `scratch` holding at least `multiply_need(ap.len(), bp.len(), t)` limbs.
    pub(crate) const fn multiply(
      rp: &mut [Limb],
      ap: &[Limb],
      bp: &[Limb],
      scratch: &mut [Limb],
      t: Thresholds,
    ) {
      let (ap, bp) = if ap.len() < bp.len() {
        (bp, ap)
      } else {
        (ap, bp)
      };
      let (an, bn) = (ap.len(), bp.len());
      debug_assert!(bn >= 1 && rp.len() == an + bn, "invalid multiply lengths");
      if bn < t.karatsuba {
        multiply_basecase(rp, ap, bp);
      } else if an >= t.toom4 && bn > 3 * an.div_ceil(4) {
        toom4(rp, ap, bp, scratch, t);
      } else if an >= t.toom3 && bn > 2 * an.div_ceil(3) {
        toom3(rp, ap, bp, scratch, t);
      } else if bn > an.div_ceil(2) {
        karatsuba(rp, ap, bp, scratch, t);
      } else {
        multiply_pieces(rp, ap, bp, scratch, t);
      }
    }

    /// At least the scratch limbs that `multiply` touches for operands of `an` and `bn` limbs.
    pub(crate) const fn multiply_need(an: usize, bn: usize, t: Thresholds) -> usize {
      let (an, bn) = if an < bn { (bn, an) } else { (an, bn) };
      if bn < t.karatsuba {
        0
      } else if an >= t.toom4 && bn > 3 * an.div_ceil(4) {
        let k = an.div_ceil(4);
        let s = an - 3 * k;
        let tb = bn - 3 * k;
        let recursive = larger(
          larger(k + 1, multiply_need(k + 1, k + 1, t)),
          larger(multiply_need(k, k, t), multiply_need(s, tb, t)),
        );
        8 * k + 8 + recursive
      } else if an >= t.toom3 && bn > 2 * an.div_ceil(3) {
        let k = an.div_ceil(3);
        let s = an - 2 * k;
        let tb = bn - 2 * k;
        let recursive = larger(
          multiply_need(k + 1, k + 1, t),
          larger(multiply_need(k, k, t), multiply_need(s, tb, t)),
        );
        6 * k + 6 + recursive
      } else if bn > an.div_ceil(2) {
        let n = an - an / 2;
        let s = an / 2;
        let tb = bn - n;
        2 * n + larger(multiply_need(n, n, t), multiply_need(s, tb, t))
      } else {
        let mut need = multiply_need(bn, bn, t);
        if an >= 2 * bn {
          need = larger(need, 2 * bn + multiply_need(bn, bn, t));
        }
        let r = an % bn;
        if r > 0 {
          need = larger(need, r + bn + multiply_need(bn, r, t));
        }
        need
      }
    }

    /// Shifts `acc` left in place by `bits` bits, returning the bits shifted out of the top.
    /// Requires `0 < bits < B`.
    const fn shl_assign(acc: &mut [Limb], bits: u32) -> Limb {
      debug_assert!(bits > 0 && bits < Limb::BITS, "invalid shift amount");
      let mut carry: Limb = 0;
      let mut i = 0;
      while i < acc.len() {
        let limb = acc[i];
        acc[i] = (limb << bits) | carry;
        carry = limb >> (Limb::BITS - bits);
        i += 1;
      }
      carry
    }

    /// `rp = ap * ap` by schoolbook squaring over slices (GMP's `mpn_sqr_basecase`), writing
    /// every limb of `rp`. Requires `ap.len() >= 1` and `rp.len() == 2 * ap.len()`.
    const fn square_basecase(rp: &mut [Limb], ap: &[Limb]) {
      let n = ap.len();
      debug_assert!(n >= 1 && rp.len() == 2 * n, "invalid square basecase length");
      if n == 1 {
        (rp[0], rp[1]) = $carrying_mul_add(ap[0], ap[0], 0, 0);
        return;
      }
      let carry = mul_limb(part_mut(rp, 1, n - 1), part(ap, 1, n - 1), ap[0]);
      rp[n] = carry;
      let mut i = 1;
      while i < n - 1 {
        let carry = mul_limb_add(
          part_mut(rp, 2 * i + 1, n - 1 - i),
          part(ap, i + 1, n - 1 - i),
          ap[i],
        );
        rp[n + i] = carry;
        i += 1;
      }
      rp[0] = 0;
      let top = shl_assign(part_mut(rp, 1, 2 * n - 2), 1);
      rp[2 * n - 1] = top;
      let mut carry: Limb = 0;
      i = 0;
      while i < n {
        // `(2^B - 1)^2 + (2^B - 1) + 1 = 2^(2B) - 2^B < 2^(2B)`, so `carry` fits in a limb.
        let (low, high) = $carrying_mul_add(ap[i], ap[i], carry, rp[2 * i]);
        rp[2 * i] = low;
        let (sum, overflow) = rp[2 * i + 1].overflowing_add(high);
        rp[2 * i + 1] = sum;
        carry = overflow as Limb;
        i += 1;
      }
      debug_assert!(carry == 0, "squaring basecase overflowed");
    }

    /// `rp = ap * ap` by Karatsuba's squaring (GMP's `mpn_toom2_sqr`). Requires
    /// `ap.len() >= 2`, `rp.len() == 2 * ap.len()`, and `scratch` holding at least
    /// `square_need(ap.len(), t)` limbs.
    const fn square_karatsuba(rp: &mut [Limb], ap: &[Limb], scratch: &mut [Limb], t: Thresholds) {
      let an = ap.len();
      let n = an - an / 2;
      let s = an / 2;
      let (a0, a1) = ap.split_at(n);
      diff_abs(rp.split_at_mut(n).0, a0, a1);
      let (vm1, rest) = scratch.split_at_mut(2 * n);
      square(vm1, rp.split_at(n).0, rest, t);
      square(part_mut(rp, 2 * n, 2 * s), a1, rest, t);
      square(rp.split_at_mut(2 * n).0, a0, rest, t);
      interpolate_karatsuba(rp, vm1, n, 2 * s, false);
    }

    /// `rp = ap * ap`. Requires `ap.len() >= 1`, `rp.len() == 2 * ap.len()`, and `scratch` holding
    /// at least `square_need(ap.len(), t)` limbs.
    pub(crate) const fn square(
      rp: &mut [Limb],
      ap: &[Limb],
      scratch: &mut [Limb],
      t: Thresholds,
    ) {
      let n = ap.len();
      debug_assert!(n >= 1 && rp.len() == 2 * n, "invalid square lengths");
      if n < t.square_karatsuba {
        square_basecase(rp, ap);
      } else if n >= t.square_toom4 {
        square_toom4(rp, ap, scratch, t);
      } else if n >= t.square_toom3 {
        square_toom3(rp, ap, scratch, t);
      } else {
        square_karatsuba(rp, ap, scratch, t);
      }
    }

    /// At least the scratch limbs that `square` touches for an operand of `n` limbs.
    const fn square_need(n: usize, t: Thresholds) -> usize {
      if n < t.square_karatsuba {
        0
      } else if n >= t.square_toom4 {
        let k = n.div_ceil(4);
        let s = n - 3 * k;
        let recursive = larger(
          larger(k + 1, square_need(k + 1, t)),
          larger(square_need(k, t), square_need(s, t)),
        );
        8 * k + 8 + recursive
      } else if n >= t.square_toom3 {
        let k = n.div_ceil(3);
        let s = n - 2 * k;
        let recursive = larger(
          square_need(k + 1, t),
          larger(square_need(k, t), square_need(s, t)),
        );
        6 * k + 6 + recursive
      } else {
        let h = n - n / 2;
        2 * h + larger(square_need(h, t), square_need(n / 2, t))
      }
    }

    /// The low `rp.len()` limbs of `ap * bp` by schoolbook rows. Requires
    /// `ap.len() == rp.len()`, `bp.len() == rp.len()` and `rp.len() >= 1`.
    const fn low_product_basecase(rp: &mut [Limb], ap: &[Limb], bp: &[Limb]) {
      let n = rp.len();
      debug_assert!(
        n >= 1 && ap.len() == n && bp.len() == n,
        "invalid low basecase lengths"
      );
      mul_limb(rp, ap, bp[0]);
      let mut j = 1;
      while j < n {
        mul_limb_add(part_mut(rp, j, n - j), ap.split_at(n - j).0, bp[j]);
        j += 1;
      }
    }

    /// The high part's length in Mulders' low product of `n` limbs (GMP's `mpn_dc_mullo_n` split).
    const fn low_product_split(n: usize, t: Thresholds) -> usize {
      let split = if n < t.karatsuba * 36 / 25 {
        n / 2
      } else if n < t.toom3 * 36 / 25 {
        (n as u64 * 11 / 36) as usize
      } else if n < t.toom4 * 40 / 31 {
        (n as u64 * 9 / 40) as usize
      } else {
        (n as u64 * 7 / 39) as usize
      };
      larger(1, split)
    }

    /// The low `rp.len()` limbs of `ap * bp` by Mulders' short product (GMP's `mpn_dc_mullo_n`).
    /// Requires `ap.len() == rp.len()`, `bp.len() == rp.len()`, `rp.len() >= 1`, and `scratch`
    /// holding at least `low_product_need(rp.len(), t)` limbs.
    const fn low_product(
      rp: &mut [Limb],
      ap: &[Limb],
      bp: &[Limb],
      scratch: &mut [Limb],
      t: Thresholds,
    ) {
      let n = rp.len();
      debug_assert!(
        n >= 1 && ap.len() == n && bp.len() == n,
        "invalid low product lengths"
      );
      if n < t.low_product {
        low_product_basecase(rp, ap, bp);
        return;
      }
      let n1 = low_product_split(n, t);
      let n2 = n - n1;
      let (full, rest) = scratch.split_at_mut(2 * n2);
      multiply(full, ap.split_at(n2).0, bp.split_at(n2).0, rest, t);
      let mut i = 0;
      while i < n {
        rp[i] = full[i];
        i += 1;
      }
      let (low_part, rest) = scratch.split_at_mut(n1);
      low_product(low_part, part(ap, n2, n1), bp.split_at(n1).0, rest, t);
      add_n(part_mut(rp, n2, n1), low_part);
      low_product(low_part, ap.split_at(n1).0, part(bp, n2, n1), rest, t);
      add_n(part_mut(rp, n2, n1), low_part);
    }

    /// At least the scratch limbs that `low_product` touches for operands of `n` limbs.
    const fn low_product_need(n: usize, t: Thresholds) -> usize {
      if n < t.low_product {
        0
      } else {
        let n1 = low_product_split(n, t);
        let n2 = n - n1;
        larger(
          2 * n2 + multiply_need(n2, n2, t),
          n1 + low_product_need(n1, t),
        )
      }
    }

    /// The inverse of 3 modulo `2^B`, for exact division by 3 in Toom interpolation.
    const INVERSE_OF_3: Limb = inverse_of_odd_limb(3);

    /// The inverse of 5 modulo `2^B`, for exact division by 5 in Toom-4 interpolation.
    const INVERSE_OF_5: Limb = inverse_of_odd_limb(5);

    /// `acc = x - acc` over their common length, equal; the borrow out.
    const fn rsub_assign(acc: &mut [Limb], x: &[Limb]) -> bool {
      debug_assert!(acc.len() == x.len(), "operands differ in length");
      let mut borrow = false;
      let mut i = 0;
      while i < x.len() {
        let (partial, first) = x[i].overflowing_sub(acc[i]);
        let (limb, second) = partial.overflowing_sub(borrow as Limb);
        acc[i] = limb;
        borrow = first || second;
        i += 1;
      }
      borrow
    }

    /// Shifts `acc` right in place by `bits` bits, returning the bits shifted out of the bottom.
    /// Requires `0 < bits < B`.
    const fn shr_assign(acc: &mut [Limb], bits: u32) -> Limb {
      debug_assert!(bits > 0 && bits < Limb::BITS, "invalid shift amount");
      if acc.is_empty() {
        return 0;
      }
      let out = acc[0] & (Limb::MAX >> (Limb::BITS - bits));
      let mut i = 0;
      while i < acc.len() {
        let hi = if i + 1 < acc.len() { acc[i + 1] } else { 0 };
        acc[i] = (acc[i] >> bits) | (hi << (Limb::BITS - bits));
        i += 1;
      }
      out
    }

    /// `acc /= d` in place for an odd `d` that divides `acc`, with `inverse` its inverse modulo
    /// `2^B` (GMP's `mpn_divexact_1`).
    const fn divexact_limb(acc: &mut [Limb], d: Limb, inverse: Limb) {
      debug_assert!(
        d & 1 == 1 && d.wrapping_mul(inverse) == 1,
        "invalid exact divisor"
      );
      let mut borrow: Limb = 0;
      let mut i = 0;
      while i < acc.len() {
        let (diff, underflow) = acc[i].overflowing_sub(borrow);
        let q = diff.wrapping_mul(inverse);
        acc[i] = q;
        let (_, high) = $carrying_mul_add(q, d, 0, 0);
        // `high(q * d)` is at most `2^B - 2`, so adding `underflow` stays within `Limb`.
        borrow = high + underflow as Limb;
        i += 1;
      }
      debug_assert!(borrow == 0, "exact division left a borrow");
    }

    /// `acc -= x * m`, the borrow through the rest of `acc`; the borrow out of `acc`. Requires
    /// `x.len() <= acc.len()`.
    const fn mul_limb_sub(acc: &mut [Limb], x: &[Limb], m: Limb) -> bool {
      debug_assert!(x.len() <= acc.len(), "subtrahend longer than accumulator");
      let mut carry: Limb = 0;
      let mut i = 0;
      while i < x.len() {
        let (low, high) = $carrying_mul_add(x[i], m, carry, 0);
        let (diff, borrow) = acc[i].overflowing_sub(low);
        acc[i] = diff;
        // `high == 2^B - 1` occurs only when `low == 0` (`borrow == false`), so `carry` fits.
        carry = high + borrow as Limb;
        i += 1;
      }
      let rest = acc.split_at_mut(x.len()).1;
      if carry == 0 {
        false
      } else if rest.is_empty() {
        true
      } else {
        sub_assign(rest, &[carry])
      }
    }

    /// `acc *= m` in place over its limbs; the carry limb.
    const fn scale_assign(acc: &mut [Limb], m: Limb) -> Limb {
      let mut carry: Limb = 0;
      let mut i = 0;
      while i < acc.len() {
        (acc[i], carry) = $carrying_mul_add(acc[i], m, carry, 0);
        i += 1;
      }
      carry
    }

    /// Adds `coefficient` into `rp` starting at index `at`. Requires `at <= rp.len()`, any limbs
    /// of `coefficient` past `rp` to be zero, and the addition not to carry out of `rp`.
    const fn add_coefficient(rp: &mut [Limb], coefficient: &[Limb], at: usize) {
      debug_assert!(at <= rp.len(), "coefficient offset past product");
      let room = rp.len() - at;
      let used = smaller(coefficient.len(), room);
      let mut i = used;
      while i < coefficient.len() {
        debug_assert!(coefficient[i] == 0, "nonzero coefficient past product");
        i += 1;
      }
      let carry = add_assign(part_mut(rp, at, room), coefficient.split_at(used).0);
      debug_assert!(!carry, "coefficient addition overflowed");
    }

    /// Evaluates a four-part operand `x` of `3 * k + sx` limbs (`1 <= sx <= k`) at `point` (1 or 2)
    /// into `ep` and `|x(-point)|` into `em`, returning whether `x(-point) < 0`. `ep`, `em` and
    /// `tmp` each hold `k + 1` limbs.
    const fn toom4_evaluate_pm(
      ep: &mut [Limb],
      em: &mut [Limb],
      tmp: &mut [Limb],
      x: &[Limb],
      k: usize,
      point: u8,
    ) -> bool {
      let sx = x.len() - 3 * k;
      debug_assert!(
        ep.len() == k + 1 && em.len() == k + 1 && tmp.len() == k + 1 && sx >= 1 && sx <= k,
        "invalid Toom-4 evaluation lengths"
      );
      let (x0, x1, x2, x3) = (
        part(x, 0, k),
        part(x, k, k),
        part(x, 2 * k, k),
        part(x, 3 * k, sx),
      );
      if point == 1 {
        ep[k] = add_sum(ep.split_at_mut(k).0, x0, x2) as Limb;
        tmp[k] = add_sum(tmp.split_at_mut(k).0, x1, x3) as Limb;
      } else {
        let mut i = 0;
        while i < k {
          ep[i] = x2[i];
          i += 1;
        }
        ep[k] = 0;
        let shifted = shl_assign(ep, 2);
        debug_assert!(shifted == 0, "Toom-4 evaluation shift overflowed");
        let carried = add_assign(ep, x0);
        debug_assert!(!carried, "Toom-4 evaluation sum overflowed");
        i = 0;
        while i < sx {
          tmp[i] = x3[i];
          i += 1;
        }
        while i <= k {
          tmp[i] = 0;
          i += 1;
        }
        let shifted = shl_assign(tmp, 2);
        debug_assert!(shifted == 0, "Toom-4 evaluation shift overflowed");
        let carried = add_assign(tmp, x1);
        debug_assert!(!carried, "Toom-4 evaluation sum overflowed");
        let shifted = shl_assign(tmp, 1);
        debug_assert!(shifted == 0, "Toom-4 evaluation shift overflowed");
      }
      let negative = diff_abs(em, ep, tmp);
      let carried = add_assign(ep, tmp);
      debug_assert!(!carried, "Toom-4 evaluation sum overflowed");
      negative
    }

    /// Evaluates `2^3 * a(1/2) = 8 * x0 + 4 * x1 + 2 * x2 + x3` into `e` of `k + 1` limbs for a
    /// four-part operand `x` of `3 * k + sx` limbs.
    const fn toom4_evaluate_half(e: &mut [Limb], x: &[Limb], k: usize) {
      let sx = x.len() - 3 * k;
      debug_assert!(
        e.len() == k + 1 && sx >= 1 && sx <= k,
        "invalid Toom-4 half evaluation lengths"
      );
      let (x0, x1, x2, x3) = (
        part(x, 0, k),
        part(x, k, k),
        part(x, 2 * k, k),
        part(x, 3 * k, sx),
      );
      let mut i = 0;
      while i < k {
        e[i] = x0[i];
        i += 1;
      }
      e[k] = 0;
      let s1 = shl_assign(e, 1);
      let c1 = add_assign(e, x1);
      let s2 = shl_assign(e, 1);
      let c2 = add_assign(e, x2);
      let s3 = shl_assign(e, 1);
      let c3 = add_assign(e, x3);
      debug_assert!(
        s1 == 0 && !c1 && s2 == 0 && !c2 && s3 == 0 && !c3,
        "Toom-4 half evaluation overflowed"
      );
    }

    /// Interpolates a Toom-4 product in place in `rp[..6 * k + st]`, where `rp[..2 * k]` holds
    /// `v0`, `rp[2 * k..4 * k + 2]` holds `v1`, `rp[6 * k..]` holds `vinf`, and `points` holds
    /// `V2`, `VM2`, `VH` and `VM1` back-to-back (`2 * k + 2` limbs each).
    const fn interpolate_toom4(
      rp: &mut [Limb],
      points: &mut [Limb],
      k: usize,
      st: usize,
      neg2: bool,
      neg1: bool,
    ) {
      let m = 2 * k + 2;
      debug_assert!(
        k >= 1 && rp.len() == 6 * k + st && points.len() == 4 * m,
        "invalid Toom-4 interpolation lengths"
      );
      let (v2, pts) = points.split_at_mut(m);
      let (vm2, pts) = pts.split_at_mut(m);
      let (vh, vm1) = pts.split_at_mut(m);
      {
        let (v0, hi) = rp.split_at_mut(2 * k);
        let (v1, hi) = hi.split_at_mut(m);
        let vinf = hi.split_at(2 * k - 2).1;
        // Every subtraction is non-negative and every division exact for values above 4-bit limbs.
        let b1 = if neg1 {
          add_n(vm1, v1)
        } else {
          rsub_assign(vm1, v1)
        };
        let r1 = shr_assign(vm1, 1);
        let b2 = sub_assign(v1, vm1);
        let b3 = if neg2 {
          add_n(vm2, v2)
        } else {
          rsub_assign(vm2, v2)
        };
        let r2 = shr_assign(vm2, 1);
        let b4 = sub_assign(v2, vm2);
        let r3 = shr_assign(vm2, 1);
        debug_assert!(
          !b1 && r1 == 0 && !b2 && !b3 && r2 == 0 && !b4 && r3 == 0,
          "Toom-4 sign elimination overflowed"
        );
        let b5 = sub_assign(v1, v0);
        let b6 = sub_assign(v1, vinf);
        let b7 = sub_assign(v2, v0);
        let b8 = mul_limb_sub(v2, vinf, 64);
        let r4 = shr_assign(v2, 2);
        let b9 = sub_assign(v2, v1);
        debug_assert!(
          !b5 && !b6 && !b7 && !b8 && r4 == 0 && !b9,
          "Toom-4 even interpolation borrowed"
        );
        divexact_limb(v2, 3, INVERSE_OF_3);
        let b10 = sub_assign(v1, v2);
        let b11 = mul_limb_sub(vh, v0, 64);
        let b12 = mul_limb_sub(vh, v1, 16);
        let b13 = mul_limb_sub(vh, v2, 4);
        let b14 = sub_assign(vh, vinf);
        let r5 = shr_assign(vh, 1);
        debug_assert!(
          !b10 && !b11 && !b12 && !b13 && !b14 && r5 == 0,
          "Toom-4 half interpolation borrowed"
        );
        let b15 = sub_assign(vm2, vm1);
        divexact_limb(vm2, 3, INVERSE_OF_3);
        let b16 = sub_assign(vh, vm1);
        divexact_limb(vh, 3, INVERSE_OF_3);
        let c5 = scale_assign(vm1, 5);
        let b17 = sub_assign(vm1, vm2);
        let b18 = sub_assign(vm1, vh);
        divexact_limb(vm1, 3, INVERSE_OF_3);
        let b19 = sub_assign(vm2, vm1);
        divexact_limb(vm2, 5, INVERSE_OF_5);
        let b20 = sub_assign(vh, vm1);
        divexact_limb(vh, 5, INVERSE_OF_5);
        debug_assert!(
          !b15 && !b16 && c5 == 0 && !b17 && !b18 && !b19 && !b20,
          "Toom-4 odd interpolation borrowed"
        );
      }
      // `v0` ends at `2k`, `v1` at `4k + 2` and `vinf` starts at `6k`; zero the gap before adding.
      let mut i = 4 * k + 2;
      while i < 6 * k {
        rp[i] = 0;
        i += 1;
      }
      add_coefficient(rp, vh, k);
      add_coefficient(rp, vm1, 3 * k);
      add_coefficient(rp, v2, 4 * k);
      add_coefficient(rp, vm2, 5 * k);
    }

    /// `rp = ap * bp` by Toom-Cook 4-way (GMP's `mpn_toom44_mul`). Requires
    /// `ap.len() >= bp.len() > 3 * ap.len().div_ceil(4)`, `rp.len() == ap.len() + bp.len()`, and
    /// `scratch` holding at least `multiply_need(ap.len(), bp.len(), t)` limbs.
    const fn toom4(
      rp: &mut [Limb],
      ap: &[Limb],
      bp: &[Limb],
      scratch: &mut [Limb],
      t: Thresholds,
    ) {
      let (an, bn) = (ap.len(), bp.len());
      let k = an.div_ceil(4);
      let (s, tb) = (an - 3 * k, bn - 3 * k);
      debug_assert!(
        s > 0 && s <= k && tb > 0 && tb <= k && rp.len() == an + bn,
        "invalid Toom-4 lengths"
      );
      let m = 2 * k + 2;
      let (points, rest) = scratch.split_at_mut(4 * m);
      let (neg2, neg1) = {
        let (v2, pts) = points.split_at_mut(m);
        let (vm2, pts) = pts.split_at_mut(m);
        let (vh, vm1) = pts.split_at_mut(m);
        let neg2 = {
          let tmp = rest.split_at_mut(k + 1).0;
          let (apx, r1) = rp.split_at_mut(k + 1);
          let (amx, r2) = r1.split_at_mut(k + 1);
          let (bmx, r3) = r2.split_at_mut(k + 1);
          let bpx = part_mut(r3, k - 1, k + 1);
          toom4_evaluate_pm(apx, amx, tmp, ap, k, 2)
            != toom4_evaluate_pm(bpx, bmx, tmp, bp, k, 2)
        };
        multiply(v2, part(rp, 0, k + 1), part(rp, 4 * k + 2, k + 1), rest, t);
        multiply(vm2, part(rp, k + 1, k + 1), part(rp, 2 * k + 2, k + 1), rest, t);
        {
          let (apx, r1) = rp.split_at_mut(k + 1);
          let bpx = part_mut(r1, 3 * k + 1, k + 1);
          toom4_evaluate_half(apx, ap, k);
          toom4_evaluate_half(bpx, bp, k);
        }
        multiply(vh, part(rp, 0, k + 1), part(rp, 4 * k + 2, k + 1), rest, t);
        let neg1 = {
          let tmp = rest.split_at_mut(k + 1).0;
          let (apx, r1) = rp.split_at_mut(k + 1);
          let (amx, r2) = r1.split_at_mut(k + 1);
          let (bmx, r3) = r2.split_at_mut(k + 1);
          let bpx = part_mut(r3, k - 1, k + 1);
          toom4_evaluate_pm(apx, amx, tmp, ap, k, 1)
            != toom4_evaluate_pm(bpx, bmx, tmp, bp, k, 1)
        };
        multiply(vm1, part(rp, k + 1, k + 1), part(rp, 2 * k + 2, k + 1), rest, t);
        (neg2, neg1)
      };
      // `apx` stays below `2k`, `v1` fills `2k..4k + 2` and `bpx` starts at `4k + 2`.
      {
        let (low_rp, high_rp) = rp.split_at_mut(2 * k);
        let (v1, tail_rp) = high_rp.split_at_mut(m);
        multiply(v1, low_rp.split_at(k + 1).0, tail_rp.split_at(k + 1).0, rest, t);
      }
      multiply(rp.split_at_mut(2 * k).0, ap.split_at(k).0, bp.split_at(k).0, rest, t);
      multiply(part_mut(rp, 6 * k, s + tb), part(ap, 3 * k, s), part(bp, 3 * k, tb), rest, t);
      interpolate_toom4(rp, points, k, s + tb, neg2, neg1);
    }

    /// `rp = ap * ap` by Toom-Cook 4-way (GMP's `mpn_toom4_sqr`). Requires `ap.len() >= 10`,
    /// `rp.len() == 2 * ap.len()`, and `scratch` holding at least `square_need(ap.len(), t)` limbs.
    const fn square_toom4(rp: &mut [Limb], ap: &[Limb], scratch: &mut [Limb], t: Thresholds) {
      let n = ap.len();
      let k = n.div_ceil(4);
      let s = n - 3 * k;
      debug_assert!(
        n >= 10 && s > 0 && s <= k && rp.len() == 2 * n,
        "invalid Toom-4 square lengths"
      );
      let m = 2 * k + 2;
      let (points, rest) = scratch.split_at_mut(4 * m);
      {
        let (v2, pts) = points.split_at_mut(m);
        let (vm2, pts) = pts.split_at_mut(m);
        let (vh, vm1) = pts.split_at_mut(m);
        {
          let tmp = rest.split_at_mut(k + 1).0;
          let (apx, r1) = rp.split_at_mut(k + 1);
          toom4_evaluate_pm(apx, r1.split_at_mut(k + 1).0, tmp, ap, k, 2);
        }
        square(v2, rp.split_at(k + 1).0, rest, t);
        square(vm2, part(rp, k + 1, k + 1), rest, t);
        toom4_evaluate_half(rp.split_at_mut(k + 1).0, ap, k);
        square(vh, rp.split_at(k + 1).0, rest, t);
        {
          let tmp = rest.split_at_mut(k + 1).0;
          let (apx, r1) = rp.split_at_mut(k + 1);
          toom4_evaluate_pm(apx, r1.split_at_mut(k + 1).0, tmp, ap, k, 1);
        }
        square(vm1, part(rp, k + 1, k + 1), rest, t);
      }
      {
        let (low_rp, high_rp) = rp.split_at_mut(2 * k);
        square(high_rp.split_at_mut(m).0, low_rp.split_at(k + 1).0, rest, t);
      }
      square(rp.split_at_mut(2 * k).0, ap.split_at(k).0, rest, t);
      square(part_mut(rp, 6 * k, 2 * s), part(ap, 3 * k, s), rest, t);
      interpolate_toom4(rp, points, k, 2 * s, false, false);
    }

    /// Evaluates a three-part operand `x` of `2 * k + sx` limbs (`1 <= sx <= k`) at `point` (`-1`,
    /// `1` or `2`) into `out` (`k + 1` limbs), returning whether `x(-1) < 0` for `point == -1`.
    /// Requires `tmp` to hold `k + 1` limbs when `point == -1`.
    const fn toom3_evaluate(
      out: &mut [Limb],
      tmp: &mut [Limb],
      x: &[Limb],
      k: usize,
      point: i8,
    ) -> bool {
      let sx = x.len() - 2 * k;
      debug_assert!(
        out.len() == k + 1 && sx >= 1 && sx <= k,
        "invalid Toom-3 evaluation lengths"
      );
      let (x0, x1, x2) = (part(x, 0, k), part(x, k, k), part(x, 2 * k, sx));
      if point == 1 {
        out[k] = add_sum(out.split_at_mut(k).0, x0, x1) as Limb;
        let carried = add_assign(out, x2);
        debug_assert!(!carried, "Toom-3 evaluation sum overflowed");
        false
      } else if point == -1 {
        debug_assert!(tmp.len() == k + 1, "invalid Toom-3 temp length");
        tmp[k] = add_sum(tmp.split_at_mut(k).0, x0, x2) as Limb;
        diff_abs(out, tmp, x1)
      } else {
        let mut i = 0;
        while i < sx {
          out[i] = x2[i];
          i += 1;
        }
        while i <= k {
          out[i] = 0;
          i += 1;
        }
        let s1 = shl_assign(out, 1);
        let c1 = add_assign(out, x1);
        let s2 = shl_assign(out, 1);
        let c2 = add_assign(out, x0);
        debug_assert!(
          s1 == 0 && !c1 && s2 == 0 && !c2,
          "Toom-3 evaluation overflowed"
        );
        false
      }
    }

    /// Interpolates a Toom-3 product in place in `rp[..4 * k + st]`, where `rp[..2 * k]` holds
    /// `v0`, `rp[4 * k..]` holds `vinf`, and `points` holds `W0 = vm1`, `W1 = v1` and `W2 = v2`
    /// back-to-back (`2 * k + 2` limbs each), using Bodrato's sequence.
    const fn interpolate_toom3(
      rp: &mut [Limb],
      points: &mut [Limb],
      k: usize,
      st: usize,
      negative: bool,
    ) {
      let m = 2 * k + 2;
      debug_assert!(
        k >= 1 && rp.len() == 4 * k + st && points.len() == 3 * m,
        "invalid Toom-3 interpolation lengths"
      );
      let (w0, pts) = points.split_at_mut(m);
      let (w1, w2) = pts.split_at_mut(m);
      {
        let (v0, hi) = rp.split_at(2 * k);
        let vinf = hi.split_at(2 * k).1;
        // Every subtraction is non-negative and every division exact for values above 3-bit limbs.
        let b1 = if negative {
          add_n(w2, w0)
        } else {
          sub_assign(w2, w0)
        };
        divexact_limb(w2, 3, INVERSE_OF_3);
        let b2 = if negative {
          add_n(w0, w1)
        } else {
          rsub_assign(w0, w1)
        };
        let r1 = shr_assign(w0, 1);
        let b3 = sub_assign(w1, v0);
        let b4 = sub_assign(w2, w1);
        let r2 = shr_assign(w2, 1);
        let b5 = sub_assign(w1, w0);
        let b6 = sub_assign(w1, vinf);
        let b7 = sub_assign(w2, vinf);
        let b8 = sub_assign(w2, vinf);
        let b9 = sub_assign(w0, w2);
        debug_assert!(
          !b1 && !b2 && r1 == 0 && !b3 && !b4 && r2 == 0 && !b5 && !b6 && !b7 && !b8 && !b9,
          "Toom-3 interpolation borrowed"
        );
      }
      let mut i = 2 * k;
      while i < 4 * k {
        rp[i] = 0;
        i += 1;
      }
      add_coefficient(rp, w0, k);
      add_coefficient(rp, w1, 2 * k);
      add_coefficient(rp, w2, 3 * k);
    }

    /// `rp = ap * bp` by Toom-Cook 3-way (GMP's `mpn_toom33_mul`). Requires
    /// `ap.len() >= bp.len() > 2 * ap.len().div_ceil(3)`, `rp.len() == ap.len() + bp.len()`, and
    /// `scratch` holding at least `multiply_need(ap.len(), bp.len(), t)` limbs.
    const fn toom3(
      rp: &mut [Limb],
      ap: &[Limb],
      bp: &[Limb],
      scratch: &mut [Limb],
      t: Thresholds,
    ) {
      let (an, bn) = (ap.len(), bp.len());
      let k = an.div_ceil(3);
      let (s, tb) = (an - 2 * k, bn - 2 * k);
      debug_assert!(
        s > 0 && s <= k && tb > 0 && tb <= k && rp.len() == an + bn,
        "invalid Toom-3 lengths"
      );
      let m = 2 * k + 2;
      let (points, rest) = scratch.split_at_mut(3 * m);
      let negative = {
        let (w0, pts) = points.split_at_mut(m);
        let (w1, w2) = pts.split_at_mut(m);
        let neg = {
          let (ea, r1) = rp.split_at_mut(k + 1);
          let (eb, r2) = r1.split_at_mut(k + 1);
          let tmp = r2.split_at_mut(k + 1).0;
          toom3_evaluate(ea, tmp, ap, k, -1) != toom3_evaluate(eb, tmp, bp, k, -1)
        };
        multiply(w0, part(rp, 0, k + 1), part(rp, k + 1, k + 1), rest, t);
        {
          let mut none: [Limb; 0] = [];
          let (ea, r1) = rp.split_at_mut(k + 1);
          let eb = r1.split_at_mut(k + 1).0;
          toom3_evaluate(ea, &mut none, ap, k, 1);
          toom3_evaluate(eb, &mut none, bp, k, 1);
        }
        multiply(w1, part(rp, 0, k + 1), part(rp, k + 1, k + 1), rest, t);
        {
          let mut none: [Limb; 0] = [];
          let (ea, r1) = rp.split_at_mut(k + 1);
          let eb = r1.split_at_mut(k + 1).0;
          toom3_evaluate(ea, &mut none, ap, k, 2);
          toom3_evaluate(eb, &mut none, bp, k, 2);
        }
        multiply(w2, part(rp, 0, k + 1), part(rp, k + 1, k + 1), rest, t);
        neg
      };
      multiply(
        part_mut(rp, 4 * k, s + tb),
        part(ap, 2 * k, s),
        part(bp, 2 * k, tb),
        rest,
        t,
      );
      multiply(rp.split_at_mut(2 * k).0, ap.split_at(k).0, bp.split_at(k).0, rest, t);
      interpolate_toom3(rp, points, k, s + tb, negative);
    }

    /// `rp = ap * ap` by Toom-Cook 3-way (GMP's `mpn_toom3_sqr`). Requires `ap.len() >= 5`,
    /// `rp.len() == 2 * ap.len()`, and `scratch` holding at least `square_need(ap.len(), t)` limbs.
    const fn square_toom3(rp: &mut [Limb], ap: &[Limb], scratch: &mut [Limb], t: Thresholds) {
      let n = ap.len();
      let k = n.div_ceil(3);
      let s = n - 2 * k;
      debug_assert!(
        n >= 5 && s > 0 && s <= k && rp.len() == 2 * n,
        "invalid Toom-3 square lengths"
      );
      let m = 2 * k + 2;
      let (points, rest) = scratch.split_at_mut(3 * m);
      {
        let (w0, pts) = points.split_at_mut(m);
        let (w1, w2) = pts.split_at_mut(m);
        {
          let (ea, r1) = rp.split_at_mut(k + 1);
          toom3_evaluate(ea, r1.split_at_mut(k + 1).0, ap, k, -1);
        }
        square(w0, rp.split_at(k + 1).0, rest, t);
        {
          let mut none: [Limb; 0] = [];
          toom3_evaluate(rp.split_at_mut(k + 1).0, &mut none, ap, k, 1);
        }
        square(w1, rp.split_at(k + 1).0, rest, t);
        {
          let mut none: [Limb; 0] = [];
          toom3_evaluate(rp.split_at_mut(k + 1).0, &mut none, ap, k, 2);
        }
        square(w2, rp.split_at(k + 1).0, rest, t);
      }
      square(part_mut(rp, 4 * k, 2 * s), part(ap, 2 * k, s), rest, t);
      square(rp.split_at_mut(2 * k).0, ap.split_at(k).0, rest, t);
      interpolate_toom3(rp, points, k, 2 * s, false);
    }

    /// At least the scratch that `multiply` and `square` use for operands of at most `n` limbs
    /// each, at the thresholds of `THRESHOLDS`: none below the Karatsuba threshold, and three
    /// times `n` from it. A closed form, which the compiler evaluates for every width that a build
    /// names; the tests check it against every pair of lengths. It saturates where it would leave
    /// `usize`.
    const fn product_bound(n: usize, t: Thresholds) -> usize {
      if n < smaller(t.karatsuba, t.square_karatsuba) {
        0
      } else {
        n.saturating_mul(3)
      }
    }

    /// `lhs * rhs` modulo `2^(B * N)`, and whether the product is `2^(B * N)` or more, by one row
    /// of limb products for each of the `la` significant limbs of `lhs` over the `lb` of `rhs`,
    /// each row stopping at the top limb. Requires `la` and `lb` to be the significant limbs.
    const fn overflowing_mul_rows<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
    ) -> ([Limb; N], bool) {
      let mut product = [0; N];
      // The top limbs' product lands at `la + lb - 2`, past the top limb from `la + lb >= N + 2`.
      // A zero operand never gets there: neither length passes `N`.
      let mut overflow = la + lb >= N + 2;
      let mut i = 0;
      while i < la {
        let mut carry: Limb = 0;
        let mut j = 0;
        while j < lb && i + j < N {
          (product[i + j], carry) = $carrying_mul_add(lhs[i], rhs[j], carry, product[i + j]);
          j += 1;
        }
        // The carry of row `i` is limb `i + lb`, which no row before it has reached, or, past the
        // top limb, the overflow: a product of `N + 1` limbs carries into limb `N` only there.
        if i + lb < N {
          product[i + lb] = carry;
        } else {
          overflow |= carry != 0;
        }
        i += 1;
      }
      (product, overflow)
    }

    /// The limbs of working space that `overflowing_mul_in` uses for operands of `la` and `lb`
    /// significant limbs in a storage of `n` limbs: the scratch of their product where it fits;
    /// one limb more than the storage and the scratch where the product has `n + 1` limbs; and the
    /// low product's scratch where it has more.
    const fn overflowing_mul_need(la: usize, lb: usize, n: usize, t: Thresholds) -> usize {
      if la + lb <= n {
        multiply_need(la, lb, t)
      } else if la + lb == n + 1 {
        n + 1 + multiply_need(la, lb, t)
      } else {
        low_product_need(n, t)
      }
    }

    /// At least the limbs that `overflowing_mul_in` uses for any operands of a storage of `n`
    /// limbs: none below the Karatsuba threshold, and four times `n` from it. A closed form; it
    /// saturates.
    const fn overflowing_mul_bound(n: usize, t: Thresholds) -> usize {
      if n < t.karatsuba {
        0
      } else {
        n.saturating_mul(4)
      }
    }

    /// The arrays of the storage that `overflowing_mul`'s fast form uses: none below the
    /// Karatsuba threshold, where every product takes rows, and four from it, which hold
    /// `overflowing_mul_bound`.
    const fn overflowing_mul_fast_arrays(n: usize) -> usize {
      if n < THRESHOLDS.karatsuba { 0 } else { 4 }
    }

    /// The arrays of the storage that `overflowing_mul` declares: none below the Karatsuba
    /// threshold or when its fast arrays exceed `TABLE_BUDGET`, where every product takes rows,
    /// and four otherwise, which hold `overflowing_mul_shell_bound`.
    const fn overflowing_mul_arrays(n: usize) -> usize {
      let fast = overflowing_mul_fast_arrays(n);
      if fast.saturating_mul(n).saturating_mul(LIMB_BYTES) > $crate::TABLE_BUDGET {
        0
      } else {
        fast
      }
    }

    /// Closed-form limb bound for `overflowing_mul`: zero when `overflowing_mul` falls back to
    /// rows, and `overflowing_mul_bound` otherwise.
    const fn overflowing_mul_shell_bound(n: usize) -> usize {
      if overflowing_mul_arrays(n) == 0 {
        0
      } else {
        overflowing_mul_bound(n, THRESHOLDS)
      }
    }

    /// `lhs * rhs` modulo `2^(B * N)`, and whether the product is `2^(B * N)` or more, computed in
    /// the array that it returns, with `work` holding at least
    /// `overflowing_mul_need(la, lb, N, t)` limbs, written before they are read. Requires `la` and
    /// `lb`, the significant limbs, to be one or more. The flag comes from the lengths or from
    /// the exact product, never from carries.
    const fn overflowing_mul_in<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
      work: &mut [Limb],
      t: Thresholds,
    ) -> ([Limb; N], bool) {
      debug_assert!(
        work.len() >= overflowing_mul_need(la, lb, N, t),
        "the working space is short"
      );
      let mut product = [0; N];
      let (ap, bp) = (lhs.split_at(la).0, rhs.split_at(lb).0);
      let overflow = if la + lb <= N {
        multiply(product.split_at_mut(la + lb).0, ap, bp, work, t);
        false
      } else if la + lb == N + 1 {
        // One limb past the top: the product goes into the working space, and that limb is the
        // flag.
        let (wide, scratch) = work.split_at_mut(N + 1);
        multiply(wide, ap, bp, scratch, t);
        let mut i = 0;
        while i < N {
          product[i] = wide[i];
          i += 1;
        }
        wide[N] != 0
      } else {
        // The top limbs' product lands past the top limb: the product overflows, and its low
        // limbs are the low product of the two arrays.
        low_product(&mut product, lhs, rhs, work, t);
        true
      };
      (product, overflow)
    }

    /// `overflowing_mul_in` with `K` arrays of the storage as its working space, or, in a storage
    /// whose arrays hold more than the local buffer, with that buffer for operands whose need it
    /// holds. `overflowing_mul` checks that `K` arrays hold every need of the width.
    const fn overflowing_mul_on<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
    ) -> ([Limb; N], bool) {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } {
        let need = overflowing_mul_need(la, lb, N, THRESHOLDS);
        if need <= LOCAL_LIMBS {
          let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
          let (work, _) = local.split_at_mut(need);
          return overflowing_mul_in(lhs, rhs, la, lb, work, THRESHOLDS);
        }
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      overflowing_mul_in(lhs, rhs, la, lb, work.as_flattened_mut(), THRESHOLDS)
    }

    /// `lhs * rhs` modulo `2^(B * N)`, and whether the product is `2^(B * N)` or more. Operands
    /// whose shorter one has fewer significant limbs than the Karatsuba threshold, or any product
    /// whose fast working arrays exceed `TABLE_BUDGET`, multiply by rows; the others by the
    /// kernels of `multiply`, or by Mulders' low product where the product passes the top limb by
    /// two limbs or more, in working space that this function declares: four arrays of the storage,
    /// or a local buffer for short operands of a wide storage.
    pub(crate) const fn overflowing_mul<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
    ) -> ([Limb; N], bool) {
      let (la, lb) = (significant_limbs(lhs), significant_limbs(rhs));
      // The one check of the working space, as in `widening_mul`. The `4` of the call is
      // `overflowing_mul_arrays(N)`.
      const {
        assert!(overflowing_mul_shell_bound(N) <= overflowing_mul_arrays(N).saturating_mul(N))
      };
      if const { overflowing_mul_arrays(N) == 0 } || smaller(la, lb) < THRESHOLDS.karatsuba {
        return overflowing_mul_rows(lhs, rhs, la, lb);
      }
      overflowing_mul_on::<N, 4>(lhs, rhs, la, lb)
    }

    /// `lhs * rhs` modulo `2^(B * N)`, and whether the product is `2^(B * N)` or more, placing
    /// working space according to `place`.
    pub(crate) fn overflowing_mul_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      place: Work,
    ) -> ([Limb; N], bool) {
      let (la, lb) = (significant_limbs(lhs), significant_limbs(rhs));
      if smaller(la, lb) < THRESHOLDS.karatsuba {
        return overflowing_mul_rows(lhs, rhs, la, lb);
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { spills(overflowing_mul_fast_arrays(N), N) } {
        const {
          assert!(
            overflowing_mul_bound(N, THRESHOLDS)
              <= overflowing_mul_fast_arrays(N).saturating_mul(N)
          )
        };
        let need = overflowing_mul_need(la, lb, N, THRESHOLDS);
        return with_work(need, |work| {
          overflowing_mul_in(lhs, rhs, la, lb, work, THRESHOLDS)
        });
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      overflowing_mul(lhs, rhs)
    }

    /// `lhs * rhs` modulo `2^(B * N)`. Requires the product to be representable.
    pub(crate) const fn mul<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> [Limb; N] {
      let (product, overflow) = overflowing_mul(lhs, rhs);
      debug_assert!(!overflow, "multiplication overflowed");
      product
    }

    /// The arrays of the storage that `widening_mul`'s fast form uses for a storage of `n` limbs:
    /// none below the Karatsuba threshold, and three from it, which hold `product_bound`.
    const fn widening_mul_fast_arrays(n: usize) -> usize {
      if n < THRESHOLDS.karatsuba { 0 } else { 3 }
    }

    /// The arrays of the storage that `widening_mul` declares as its working space for a storage
    /// of `n` limbs: none below the Karatsuba threshold or when its fast arrays exceed
    /// `TABLE_BUDGET`, where every product takes rows, and three otherwise, which hold
    /// `widening_mul_shell_bound`.
    const fn widening_mul_arrays(n: usize) -> usize {
      let fast = widening_mul_fast_arrays(n);
      if fast.saturating_mul(n).saturating_mul(LIMB_BYTES) > $crate::TABLE_BUDGET {
        0
      } else {
        fast
      }
    }

    /// Closed-form limb bound for `widening_mul`: zero when `widening_mul` falls back to rows, and
    /// `product_bound` otherwise.
    const fn widening_mul_shell_bound(n: usize) -> usize {
      if widening_mul_arrays(n) == 0 {
        0
      } else {
        product_bound(n, THRESHOLDS)
      }
    }

    /// `lhs * rhs` as `2 * N` limbs in two arrays, the low `N` limbs first, by one row of limb
    /// products for each of the `la` significant limbs of `lhs`, over the `lb` of `rhs`: the limbs
    /// above them are zero and add nothing, and every limb of the product that no row reaches stays
    /// zero. Requires `la` and `lb` to be the significant limbs of `lhs` and `rhs`.
    const fn widening_mul_rows<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
    ) -> ([Limb; N], [Limb; N]) {
      let mut low = [0; N];
      let mut high = [0; N];
      let mut i = 0;
      while i < la {
        let mut carry: Limb = 0;
        let mut j = 0;
        while j < lb {
          // Limb `i + j` of the product is in `low` below `N`, and in `high` from `N`.
          if i + j < N {
            (low[i + j], carry) = $carrying_mul_add(lhs[i], rhs[j], carry, low[i + j]);
          } else {
            (high[i + j - N], carry) = $carrying_mul_add(lhs[i], rhs[j], carry, high[i + j - N]);
          }
          j += 1;
        }
        // The carry of row `i` is limb `i + lb`, below `2 * N`, which no row before it has
        // reached.
        if i + lb < N {
          low[i + lb] = carry;
        } else {
          high[i + lb - N] = carry;
        }
        i += 1;
      }
      (low, high)
    }

    /// `lhs * rhs` as `2 * N` limbs, computed in the pair that it returns, with the scratch of
    /// `multiply` in `work`, which holds at least `multiply_need(la, lb, t)` limbs and is written
    /// before it is read. Requires `la` and `lb`, the significant limbs, to be one or more.
    const fn widening_mul_in<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
      work: &mut [Limb],
      t: Thresholds,
    ) -> ([Limb; N], [Limb; N]) {
      debug_assert!(
        work.len() >= multiply_need(la, lb, t),
        "the working space is short"
      );
      // The product goes into the result: its two arrays, flattened, hold its limbs, and those
      // above them stay zero. So the working space is the scratch alone.
      let mut product: [[Limb; N]; 2] = [[0; N]; 2];
      let (rp, _) = product.as_flattened_mut().split_at_mut(la + lb);
      multiply(rp, lhs.split_at(la).0, rhs.split_at(lb).0, work, t);
      (product[0], product[1])
    }

    /// `widening_mul_in` with `K` arrays of the storage as its working space, or, in a storage
    /// whose arrays hold more than the local buffer, with that buffer for operands whose need it
    /// holds. `widening_mul` checks that `K` arrays hold every need of the width.
    const fn widening_mul_on<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
    ) -> ([Limb; N], [Limb; N]) {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } {
        let need = multiply_need(la, lb, THRESHOLDS);
        if need <= LOCAL_LIMBS {
          let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
          let (work, _) = local.split_at_mut(need);
          return widening_mul_in(lhs, rhs, la, lb, work, THRESHOLDS);
        }
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      widening_mul_in(lhs, rhs, la, lb, work.as_flattened_mut(), THRESHOLDS)
    }

    /// `lhs * rhs` as `2 * N` limbs in two arrays, the low `N` limbs first. It is below
    /// `2^(2 * B * N)`, so it does not overflow. Operands whose shorter one has fewer significant
    /// limbs than the Karatsuba threshold multiply by rows; the others by the kernels of
    /// `multiply`, in working space that this function declares: three arrays of the storage, or a
    /// local buffer for short operands of a wide storage.
    pub(crate) const fn widening_mul<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
    ) -> ([Limb; N], [Limb; N]) {
      let (la, lb) = (significant_limbs(lhs), significant_limbs(rhs));
      // The arrays hold what any two values of this width need. The check is made once, here, where
      // the count of the arrays is chosen, and for every width that a build names: the function
      // that is given the arrays checks nothing, since the compiler may evaluate its constants for
      // a count that this width never takes. The `3` of the call is `widening_mul_arrays(N)`,
      // which stable Rust cannot pass as a constant argument computed from a generic `N`.
      const {
        assert!(widening_mul_shell_bound(N) <= widening_mul_arrays(N).saturating_mul(N))
      };
      if const { widening_mul_arrays(N) == 0 } || smaller(la, lb) < THRESHOLDS.karatsuba {
        return widening_mul_rows(lhs, rhs, la, lb);
      }
      widening_mul_on::<N, 3>(lhs, rhs, la, lb)
    }

    /// `lhs * rhs` as `2 * N` limbs in two arrays, the low `N` limbs first, placing working space
    /// according to `place`.
    pub(crate) fn widening_mul_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      place: Work,
    ) -> ([Limb; N], [Limb; N]) {
      let (la, lb) = (significant_limbs(lhs), significant_limbs(rhs));
      if smaller(la, lb) < THRESHOLDS.karatsuba {
        return widening_mul_rows(lhs, rhs, la, lb);
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { spills(widening_mul_fast_arrays(N), N) } {
        const {
          assert!(product_bound(N, THRESHOLDS) <= widening_mul_fast_arrays(N).saturating_mul(N))
        };
        let need = multiply_need(la, lb, THRESHOLDS);
        return with_work(need, |work| {
          widening_mul_in(lhs, rhs, la, lb, work, THRESHOLDS)
        });
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      widening_mul(lhs, rhs)
    }

    /// `value * 10^exp`, or `None` if the product is not representable.
    pub(crate) const fn checked_mul_pow10<const N: usize>(
      value: &[Limb; N],
      mut exp: u32,
    ) -> Option<[Limb; N]> {
      let mut value = *value;
      // Each partial product is at most the full product, so the first carry decides overflow.
      while exp > 0 {
        let step = if exp < MAX_STEP { exp } else { MAX_STEP };
        match mul_add_limb(&value, Limb::pow(10, step), 0) {
          (product, 0) => value = product,
          _ => return None,
        }
        exp -= step;
      }
      Some(value)
    }

    /// `value * 10^exp`. Requires the product to be representable.
    pub(crate) const fn mul_pow10<const N: usize>(value: &[Limb; N], mut exp: u32) -> [Limb; N] {
      let mut value = *value;
      while exp > 0 {
        let step = if exp < MAX_STEP { exp } else { MAX_STEP };
        let (product, carry) = mul_add_limb(&value, Limb::pow(10, step), 0);
        debug_assert!(carry == 0, "multiplication by a power of ten overflowed");
        value = product;
        exp -= step;
      }
      value
    }

    /// `10^exp`. Requires `10^exp` to be representable.
    #[inline]
    pub(crate) const fn pow10<const N: usize>(exp: u32) -> [Limb; N] {
      mul_pow10(&one(), exp)
    }

    /// `10^digits - 1`, the largest magnitude with `digits` decimal digits. Requires `10^digits`
    /// to be representable.
    #[inline]
    pub(crate) const fn max_magnitude<const N: usize>(digits: u32) -> [Limb; N] {
      // `10^digits >= 1`, so nothing borrows.
      overflowing_sub(&pow10(digits), &one()).0
    }

    /// The significant limbs from which `div_rem_limb` divides by the reciprocal of its divisor. A
    /// shorter dividend divides a limb at a time, which costs less than the reciprocal: one
    /// division in the integer of twice the bits for limbs of 8 to 32 bits, one of `half_limbs!`
    /// for limbs of 128 bits, and for limbs of 64 bits a table read and seven products, against the
    /// one division of the limb that a dividend of one limb takes.
    const RECIPROCAL_LIMBS: usize = if Limb::BITS >= 64 { 2 } else { 3 };

    /// The quotient and the remainder of `u1 * 2^B + u0` by `d`, whose top bit is set, with `v` its
    /// reciprocal: two products and at most two corrections, by algorithm 4 of Möller and Granlund.
    /// Requires `u1 < d`, so that the quotient fits a limb.
    #[inline]
    pub(crate) const fn div_2by1(u1: Limb, u0: Limb, d: Limb, v: Limb) -> (Limb, Limb) {
      // `v * u1 + (u1 + 1) * 2^B + u0`, modulo `2^(2B)`: its high limb is the quotient, one above
      // it or, rarely, one below, and the remainder that goes with it, modulo `2^B`, tells which.
      let (low, high) = $carrying_mul_add(v, u1, u0, 0);
      let mut quotient = (high + u1).wrapping_add(1);
      let mut remainder = u0.wrapping_sub(quotient.wrapping_mul(d));
      if remainder > low {
        quotient = quotient.wrapping_sub(1);
        remainder = remainder.wrapping_add(d);
      }
      if remainder >= d {
        quotient += 1;
        remainder -= d;
      }
      (quotient, remainder)
    }

    /// Quotient and remainder of the low `len` limbs of `value`, above which every limb is zero, by
    /// a divisor of one limb that is given as the division takes it: `d`, the divisor shifted left
    /// by `shift` bits, until its top bit is set, and `v`, the reciprocal of `d`. Each quotient
    /// limb takes the two-by-one step or, with no remainder above its limb, one comparison.
    /// Requires `len <= N` and `shift < B`.
    const fn div_rem_limb_by<const N: usize>(
      value: &[Limb; N],
      len: usize,
      d: Limb,
      shift: u32,
      v: Limb,
    ) -> ([Limb; N], Limb) {
      let mut quotient = [0; N];
      // The dividend is shifted with the divisor: the bits that the shift moves out of its top limb
      // start the remainder, which stays below the shifted divisor. A shift of zero moves none, and
      // the shift by `B` bits would overflow.
      let mut remainder = if shift == 0 || len == 0 {
        0
      } else {
        value[len - 1] >> (Limb::BITS - shift)
      };
      let mut i = len;
      while i > 0 {
        i -= 1;
        let mut limb = value[i] << shift;
        if shift > 0 && i > 0 {
          limb |= value[i - 1] >> (Limb::BITS - shift);
        }
        if remainder == 0 {
          // No remainder stands above the limb, so the window is the limb alone, and a divisor
          // whose top bit is set goes into it once or not at all: a comparison in the place of the
          // step's two products. A dividend's top limb comes here whenever the shift moves none of
          // its bits out: always under a divisor that takes no shift, as `10^19` in a `u64`.
          let once = limb >= d;
          quotient[i] = once as Limb;
          remainder = if once { limb - d } else { limb };
        } else {
          (quotient[i], remainder) = div_2by1(remainder, limb, d, v);
        }
      }
      (quotient, remainder >> shift)
    }

    /// Quotient and remainder of `value / divisor`. A zero divisor panics, as native division does.
    pub(crate) const fn div_rem_limb<const N: usize>(
      value: &[Limb; N],
      divisor: Limb,
    ) -> ([Limb; N], Limb) {
      div_rem_limb_below(value, significant_limbs(value), divisor)
    }

    /// `div_rem_limb` of the low `len` limbs of `value`, above which every limb is zero, for a
    /// caller that has counted its significant limbs. Requires `len <= N`.
    const fn div_rem_limb_below<const N: usize>(
      value: &[Limb; N],
      len: usize,
      divisor: Limb,
    ) -> ([Limb; N], Limb) {
      // The reciprocal of zero would shift by `B` bits or index out of its table, and panic with
      // another message.
      if divisor == 0 {
        panic!("attempt to divide by zero");
      }
      if len < RECIPROCAL_LIMBS {
        let mut quotient = [0; N];
        let mut remainder: Limb = 0;
        let mut i = len;
        if i > 0 {
          // The top limb has no remainder above it, so it divides as the limb itself:
          // `div_rem_wide` would divide it in the integer of twice the bits, which for a limb of 64
          // bits is a library call.
          i -= 1;
          quotient[i] = value[i] / divisor;
          remainder = value[i] % divisor;
        }
        while i > 0 {
          i -= 1;
          // `remainder < divisor`, as `div_rem_wide` requires.
          (quotient[i], remainder) = $div_rem_wide(remainder, value[i], divisor);
        }
        return (quotient, remainder);
      }
      let shift = divisor.leading_zeros();
      let d = divisor << shift;
      div_rem_limb_by(value, len, d, shift, $reciprocal(d))
    }

    /// Quotient and remainder of `value / divisor`, a divisor of up to 64 bits, which a limb
    /// narrower than 64 bits does not hold. A zero divisor panics, as native division does.
    pub(crate) const fn div_rem_chunk<const N: usize>(
      value: &[Limb; N],
      divisor: u64,
    ) -> ([Limb; N], u64) {
      if divisor == 0 {
        panic!("attempt to divide by zero");
      }
      // The value is divided as 64-bit words, two a limb of 128 bits, one a limb of 64, and one for
      // each `64 / B` limbs of a narrower limb, the top one partial, by the two-by-one step of the
      // `u64` layer with the reciprocal of the shifted divisor: no division of 128 bits by 64. The
      // words above the top significant one are zero, and so are their quotients.
      let len = significant_limbs(value);
      let mut words = if Limb::BITS == 128 {
        2 * len
      } else if Limb::BITS == 64 {
        len
      } else {
        len.div_ceil((u64::BITS / Limb::BITS) as usize)
      };
      // The top limb of 128 bits may hold nothing in its high word.
      if words > 0 && word(value, words - 1) == 0 {
        words -= 1;
      }
      // One word divides as a `u64`, one hardware division, as one limb does in `div_rem_limb`, and
      // a value of no words as the word zero: neither takes a reciprocal.
      if words <= 1 {
        let low = word(value, 0);
        let mut quotient = [0; N];
        set_word(&mut quotient, 0, low / divisor);
        return (quotient, low % divisor);
      }
      let shift = divisor.leading_zeros();
      let d = divisor << shift;
      let v = $crate::int::unsigned::b64::reciprocal(d);
      let mut quotient = [0; N];
      let mut high = word(value, words - 1);
      // The bits that the shift moves out of the top word start the remainder.
      let mut remainder = if shift == 0 {
        0
      } else {
        high >> (u64::BITS - shift)
      };
      let mut k = words;
      while k > 0 {
        k -= 1;
        let low = if k > 0 { word(value, k - 1) } else { 0 };
        let digit = if shift == 0 {
          high
        } else {
          high << shift | low >> (u64::BITS - shift)
        };
        if remainder == 0 {
          // As in `div_rem_limb_by`: the word alone, which holds the shifted divisor once or not
          // at all.
          let once = digit >= d;
          set_word(&mut quotient, k, once as u64);
          remainder = if once { digit - d } else { digit };
        } else {
          let (digit_quotient, digit_remainder) =
            $crate::int::unsigned::b64::div_2by1(remainder, digit, d, v);
          set_word(&mut quotient, k, digit_quotient);
          remainder = digit_remainder;
        }
        high = low;
      }
      (quotient, remainder >> shift)
    }

    /// Writes `digit` as the 64-bit word at `index` of `value`, which [`word`] reads, into a value
    /// that is zero there: the half of a limb of 128 bits, or the limbs of the word that `value`
    /// has.
    const fn set_word<const N: usize>(value: &mut [Limb; N], index: usize, digit: u64) {
      if Limb::BITS == 128 {
        if index / 2 < N {
          value[index / 2] |= ((digit as u128) << (64 * (index % 2))) as Limb;
        }
        return;
      }
      let per_word = (u64::BITS / Limb::BITS) as usize;
      let first = index * per_word;
      let mut k = 0;
      while k < per_word && first + k < N {
        value[first + k] = (digit >> (Limb::BITS * k as u32)) as Limb;
        k += 1;
      }
    }

    /// Quotient and remainder of `value / 10^exp`.
    pub(crate) const fn div_rem_pow10<const N: usize>(
      value: &[Limb; N],
      exp: u32,
    ) -> ([Limb; N], [Limb; N]) {
      // Dividing by the factors of `10^exp` in turn truncates once, as dividing by `10^exp` does.
      // A power of ten that a limb holds divides once, and that division leaves the remainder: no
      // product rebuilds it.
      if N > 0 && exp > 0 && exp <= MAX_STEP {
        let (d, shift, v) = POW10_RECIPROCALS[exp as usize - 1];
        let (quotient, low) = div_rem_limb_by(value, significant_limbs(value), d, shift, v);
        let mut remainder = [0; N];
        remainder[0] = low;
        return (quotient, remainder);
      }
      let mut quotient = *value;
      let mut rest = exp;
      while rest > 0 {
        let step = if rest < MAX_STEP { rest } else { MAX_STEP };
        // The reciprocal of `10^step` is a constant, so the division takes it at every length.
        let (d, shift, v) = POW10_RECIPROCALS[step as usize - 1];
        quotient = div_rem_limb_by(&quotient, significant_limbs(&quotient), d, shift, v).0;
        rest -= step;
      }
      // `quotient * 10^exp <= value`, so neither the product nor the difference overflows.
      let (remainder, borrow) = overflowing_sub(value, &mul_pow10(&quotient, exp));
      debug_assert!(!borrow, "remainder of a division by a power of ten");
      (quotient, remainder)
    }

    /// The reciprocal of the pair `(d1, d0)`, whose top bit is set:
    /// `(2^(3B) - 1) / (d1 * 2^B + d0) - 2^B`, from the reciprocal of `d1` by algorithm 6 of Möller
    /// and Granlund, with products alone.
    const fn reciprocal_pair(d1: Limb, d0: Limb) -> Limb {
      // The reciprocal of `d1` lowered by the effect of `d0`, by at most four, each test a carry of
      // the low limbs of `(d1, d0) * (2^B + v)`.
      let mut v = $reciprocal(d1);
      let mut p = d1.wrapping_mul(v).wrapping_add(d0);
      if p < d0 {
        v = v.wrapping_sub(1);
        if p >= d1 {
          v = v.wrapping_sub(1);
          p = p.wrapping_sub(d1);
        }
        p = p.wrapping_sub(d1);
      }
      let (t0, t1) = $carrying_mul_add(v, d0, 0, 0);
      p = p.wrapping_add(t1);
      if p < t1 {
        v = v.wrapping_sub(1);
        if p > d1 || (p == d1 && t0 >= d0) {
          v = v.wrapping_sub(1);
        }
      }
      v
    }

    /// The quotient limb of the window `(u2, u1, u0)` by the pair `(d1, d0)`, whose top bit is set,
    /// and the two limbs of the remainder, high first, with `v` the reciprocal of the pair: two
    /// products and at most two corrections, by algorithm 5 of Möller and Granlund. Requires
    /// `(u2, u1) < (d1, d0)`, so that the quotient fits a limb.
    const fn quotient_limb(
      u2: Limb,
      u1: Limb,
      u0: Limb,
      d1: Limb,
      d0: Limb,
      v: Limb,
    ) -> (Limb, Limb, Limb) {
      // `v * u2 + (u2, u1)`: its high limb, plus one, is the quotient, one above it or, rarely, one
      // below, and the remainder that goes with it, modulo `2^(2B)`, tells which.
      let (low, high) = $carrying_mul_add(v, u2, u1, 0);
      let mut quotient = high + u2;
      // `(u1, u0) - quotient * (d1, d0) - (d1, d0)`, modulo `2^(2B)`.
      let r1 = u1.wrapping_sub(d1.wrapping_mul(quotient));
      let (r0, borrow) = u0.overflowing_sub(d0);
      let r1 = r1.wrapping_sub(d1).wrapping_sub(borrow as Limb);
      let (t0, t1) = $carrying_mul_add(d0, quotient, 0, 0);
      let (mut r0, borrow) = r0.overflowing_sub(t0);
      let mut r1 = r1.wrapping_sub(t1).wrapping_sub(borrow as Limb);
      quotient = quotient.wrapping_add(1);
      if r1 >= low {
        quotient = quotient.wrapping_sub(1);
        let (sum, carry) = r0.overflowing_add(d0);
        r0 = sum;
        r1 = r1.wrapping_add(d1).wrapping_add(carry as Limb);
      }
      if r1 > d1 || (r1 == d1 && r0 >= d0) {
        quotient += 1;
        let (difference, borrow) = r0.overflowing_sub(d0);
        r0 = difference;
        r1 = r1 - d1 - borrow as Limb;
      }
      (quotient, r1, r0)
    }

    /// Returns `true` if the `dp.len()` limbs of `np` from index `at` are below `dp`.
    const fn is_below(np: &[Limb], at: usize, dp: &[Limb]) -> bool {
      let mut i = dp.len();
      while i > 0 {
        i -= 1;
        if np[at + i] != dp[i] {
          return np[at + i] < dp[i];
        }
      }
      false
    }

    /// Subtracts `dp` from the `dp.len()` limbs of `np` from index `at`, which are at least `dp`.
    const fn subtract_at(np: &mut [Limb], at: usize, dp: &[Limb]) {
      let mut borrow = false;
      let mut i = 0;
      while i < dp.len() {
        let (difference, first) = np[at + i].overflowing_sub(dp[i]);
        let (difference, second) = difference.overflowing_sub(borrow as Limb);
        np[at + i] = difference;
        borrow = first || second;
        i += 1;
      }
      debug_assert!(!borrow, "the limbs were below the divisor");
    }

    /// Subtracts `q * dp[..len]` from the `len` limbs of `np` from index `at`, and returns the limb
    /// that the subtraction borrows from the limbs above them.
    const fn submul_limb(np: &mut [Limb], at: usize, dp: &[Limb], len: usize, q: Limb) -> Limb {
      let mut carry: Limb = 0;
      let mut i = 0;
      while i < len {
        let (low, high) = $carrying_mul_add(q, dp[i], carry, 0);
        let (difference, borrow) = np[at + i].overflowing_sub(low);
        np[at + i] = difference;
        // `high` is `2^B - 1` only with `low` zero, which borrows nothing, so the sum is a limb.
        carry = high + borrow as Limb;
        i += 1;
      }
      carry
    }

    /// Adds `dp` to the `dp.len()` limbs of `np` from index `at`, and returns the carry out of
    /// them.
    const fn add_back(np: &mut [Limb], at: usize, dp: &[Limb]) -> bool {
      let mut carry = false;
      let mut i = 0;
      while i < dp.len() {
        let (sum, first) = np[at + i].overflowing_add(dp[i]);
        let (sum, second) = sum.overflowing_add(carry as Limb);
        np[at + i] = sum;
        carry = first || second;
        i += 1;
      }
      carry
    }

    /// Divides the `np.len()` limbs of `np` by the `dp.len()` limbs of `dp`, whose top limb has its
    /// high bit set, with `v` the reciprocal of `dp`'s top two limbs. Leaves the remainder in the
    /// low `dp.len()` limbs of `np` and quotient limb `j` in `np[dp.len() + j]`, for each `j` below
    /// `np.len() - dp.len()`, and returns the quotient's top limb: 1 if the top `dp.len()` limbs of
    /// `np` were at least `dp`, and 0 otherwise. Requires `dp.len() >= 2` and
    /// `np.len() >= dp.len()`.
    const fn divide_schoolbook(np: &mut [Limb], dp: &[Limb], v: Limb) -> Limb {
      let (nn, dn) = (np.len(), dp.len());
      let (d1, d0) = (dp[dn - 1], dp[dn - 2]);
      // The top `dn` limbs, below `2 * dp`, lose `dp` once if they are not below it. Each window
      // below then has its top `dn` limbs below `dp`, so its quotient limb fits, and no limb above
      // `np` is read.
      let top = !is_below(np, nn - dn, dp);
      if top {
        subtract_at(np, nn - dn, dp);
      }
      let mut j = nn - dn;
      while j > 0 {
        j -= 1;
        // The window `np[j..=j + dn]`.
        let (u2, u1, u0) = (np[j + dn], np[j + dn - 1], np[j + dn - 2]);
        let quotient = if u2 == d1 && u1 == d0 {
          // `quotient_limb` requires the top two limbs below `(d1, d0)`. Here the quotient limb is
          // `2^B - 1` exactly: the window is below `dp * 2^B` and above `(2^B - 1) * dp`.
          // Subtracting `(2^B - 1) * dp` from its low `dn` limbs then borrows exactly its top limb.
          let borrow = submul_limb(np, j, dp, dn, Limb::MAX);
          debug_assert!(borrow == u2, "the window's top limb outlives the quotient limb");
          Limb::MAX
        } else {
          let (estimate, r1, r0) = quotient_limb(u2, u1, u0, d1, d0, v);
          // The step leaves the window's top three limbs less `estimate * (d1, d0)` in `(r1, r0)`;
          // the rest of `estimate * dp` comes off the low limbs, and their borrow off `(r1, r0)`.
          let borrow = submul_limb(np, j, dp, dn - 2, estimate);
          let (r0, low_borrow) = r0.overflowing_sub(borrow);
          let (r1, high_borrow) = r1.overflowing_sub(low_borrow as Limb);
          np[j + dn - 2] = r0;
          np[j + dn - 1] = r1;
          if high_borrow {
            // The estimate was one too large, which happens with a probability of about `2 / 2^B`.
            // The carry out of the addition cancels the borrow.
            let carry = add_back(np, j, dp);
            debug_assert!(carry, "the add-back cancels the borrow");
            estimate - 1
          } else {
            estimate
          }
        };
        // The remainder is in the `dn` limbs from `j`, and the window's top limb is free.
        np[j + dn] = quotient;
      }
      top as Limb
    }

    /// `qp -= 1` over `qp`; the borrow out.
    const fn decrement(qp: &mut [Limb]) -> bool {
      sub_assign(qp, &[1])
    }

    /// Divides `2 * n` limbs of `np` by the `n` limbs of `dp` (normalized, with reciprocal `v`)
    /// into `qp`, leaving the remainder in `np[..n]` and returning the quotient's top limb (GMP's
    /// `mpn_dcpi1_div_qr_n`).
    const fn divide_halves_n(
      qp: &mut [Limb],
      np: &mut [Limb],
      dp: &[Limb],
      v: Limb,
      scratch: &mut [Limb],
      t: Thresholds,
    ) -> Limb {
      let n = dp.len();
      let lo = n / 2;
      let hi = n - lo;
      debug_assert!(
        n >= 4 && np.len() == 2 * n && qp.len() == n,
        "invalid balanced halves lengths"
      );
      let (qlo, qhi) = qp.split_at_mut(lo);
      let mut qh = if hi < t.division_halves {
        let top = divide_schoolbook(part_mut(np, 2 * lo, 2 * hi), dp.split_at(lo).1, v);
        let mut i = 0;
        while i < hi {
          qhi[i] = np[2 * lo + hi + i];
          i += 1;
        }
        top
      } else {
        divide_halves_n(qhi, part_mut(np, 2 * lo, 2 * hi), dp.split_at(lo).1, v, scratch, t)
      };
      {
        let (tp, rest) = scratch.split_at_mut(n);
        multiply(tp, qhi, dp.split_at(lo).0, rest, t);
        let mut cy = sub_assign(part_mut(np, lo, n), tp) as usize;
        if qh != 0 {
          debug_assert!(qh == 1, "high quotient overflowed");
          cy += sub_assign(part_mut(np, n, lo), dp.split_at(lo).0) as usize;
        }
        while cy != 0 {
          qh -= decrement(qhi) as Limb;
          cy -= add_assign(part_mut(np, lo, n), dp) as usize;
        }
      }
      let ql = if lo < t.division_halves {
        let top = divide_schoolbook(part_mut(np, hi, 2 * lo), dp.split_at(hi).1, v);
        let mut i = 0;
        while i < lo {
          qlo[i] = np[hi + lo + i];
          i += 1;
        }
        top
      } else {
        divide_halves_n(qlo, part_mut(np, hi, 2 * lo), dp.split_at(hi).1, v, scratch, t)
      };
      {
        let (tp, rest) = scratch.split_at_mut(n);
        multiply(tp, dp.split_at(hi).0, qlo, rest, t);
        let mut cy = sub_assign(np.split_at_mut(n).0, tp) as usize;
        if ql != 0 {
          debug_assert!(ql == 1, "low quotient overflowed");
          cy += sub_assign(part_mut(np, lo, hi), dp.split_at(hi).0) as usize;
        }
        while cy != 0 {
          decrement(qlo);
          cy -= add_assign(np.split_at_mut(n).0, dp) as usize;
        }
      }
      qh
    }

    /// Divides `dn + m` limbs of `np` by `dp` (`m = qp.len() <= dn`), writing the quotient to `qp`,
    /// the remainder to `np[..dn]`, and returning the quotient's top limb.
    const fn divide_block(
      qp: &mut [Limb],
      np: &mut [Limb],
      dp: &[Limb],
      v: Limb,
      scratch: &mut [Limb],
      t: Thresholds,
    ) -> Limb {
      let (m, dn) = (qp.len(), dp.len());
      debug_assert!(
        m >= 1 && m <= dn && np.len() == dn + m && dn >= 2,
        "invalid block division lengths"
      );
      if m < t.division_halves {
        let qh = divide_schoolbook(np, dp, v);
        let mut i = 0;
        while i < m {
          qp[i] = np[dn + i];
          i += 1;
        }
        return qh;
      }
      let mut qh = divide_halves_n(
        qp,
        part_mut(np, dn - m, 2 * m),
        part(dp, dn - m, m),
        v,
        scratch,
        t,
      );
      if m < dn {
        let (tp, rest) = scratch.split_at_mut(dn);
        multiply(tp, qp, dp.split_at(dn - m).0, rest, t);
        let mut cy = sub_assign(np.split_at_mut(dn).0, tp) as usize;
        if qh != 0 {
          debug_assert!(qh == 1, "block quotient overflowed");
          cy += sub_assign(part_mut(np, m, dn - m), dp.split_at(dn - m).0) as usize;
        }
        while cy != 0 {
          qh -= decrement(qp) as Limb;
          cy -= add_assign(np.split_at_mut(dn).0, dp) as usize;
        }
      }
      qh
    }

    /// Divides `np` by `dp` (normalized, with reciprocal `v`) by halves, after Burnikel and
    /// Ziegler (GMP's `mpn_dcpi1_div_qr`), writing `np.len() - dp.len()` quotient limbs to `qp`,
    /// the remainder to `np[..dp.len()]`, and returning the quotient's top limb. Requires `scratch`
    /// to hold at least `divide_by_halves_need(np.len(), dp.len(), t)` limbs.
    const fn divide_by_halves(
      qp: &mut [Limb],
      np: &mut [Limb],
      dp: &[Limb],
      v: Limb,
      scratch: &mut [Limb],
      t: Thresholds,
    ) -> Limb {
      let (nn, dn) = (np.len(), dp.len());
      let qn = nn - dn;
      debug_assert!(
        nn > dn && dn >= 2 && qp.len() == qn,
        "invalid division by halves lengths"
      );
      if qn <= dn {
        return divide_block(qp, np, dp, v, scratch, t);
      }
      let first = (qn - 1) % dn + 1;
      let qh = divide_block(
        part_mut(qp, qn - first, first),
        part_mut(np, qn - first, dn + first),
        dp,
        v,
        scratch,
        t,
      );
      let mut j = qn - first;
      while j > 0 {
        j -= dn;
        let top = divide_halves_n(
          part_mut(qp, j, dn),
          part_mut(np, j, 2 * dn),
          dp,
          v,
          scratch,
          t,
        );
        debug_assert!(top == 0, "lower block carried out");
      }
      qh
    }

    /// At least the scratch limbs that `divide_halves_n` touches for `n` divisor limbs.
    const fn divide_halves_need(n: usize, t: Thresholds) -> usize {
      let lo = n / 2;
      let hi = n - lo;
      let high = if hi >= t.division_halves {
        divide_halves_need(hi, t)
      } else {
        0
      };
      let low = if lo >= t.division_halves {
        divide_halves_need(lo, t)
      } else {
        0
      };
      larger(larger(high, n + multiply_need(hi, lo, t)), low)
    }

    /// At least the scratch limbs that `divide_block` touches for `m` quotient limbs and `dn`
    /// divisor limbs.
    const fn divide_block_need(m: usize, dn: usize, t: Thresholds) -> usize {
      if m < t.division_halves {
        0
      } else if m < dn {
        larger(divide_halves_need(m, t), dn + multiply_need(m, dn - m, t))
      } else {
        divide_halves_need(m, t)
      }
    }

    /// At least the scratch limbs that `divide_by_halves` touches for a dividend of `nn` limbs
    /// and a divisor of `dn` limbs.
    const fn divide_by_halves_need(nn: usize, dn: usize, t: Thresholds) -> usize {
      let qn = nn - dn;
      if qn <= dn {
        divide_block_need(qn, dn, t)
      } else {
        let first = (qn - 1) % dn + 1;
        larger(divide_block_need(first, dn, t), divide_halves_need(dn, t))
      }
    }

    /// Writes the low `len` limbs of `value`, shifted left by `shift` bits, to the low `len` limbs
    /// of `out`, and returns the bits that the shift moves out of them. Requires `shift < B`,
    /// `len <= value.len()` and `len <= out.len()`.
    const fn shift_left_into(out: &mut [Limb], value: &[Limb], len: usize, shift: u32) -> Limb {
      let mut carry: Limb = 0;
      let mut i = 0;
      while i < len {
        out[i] = value[i] << shift | carry;
        // A shift of zero moves nothing out of a limb, and the shift by `B` bits would overflow.
        carry = if shift == 0 {
          0
        } else {
          value[i] >> (Limb::BITS - shift)
        };
        i += 1;
      }
      carry
    }

    /// The low `len` limbs of `limbs`, shifted right by `shift` bits, as a value of `N` limbs.
    /// Requires `shift < B`, `len <= N` and `len <= limbs.len()`.
    const fn shift_right_from<const N: usize>(limbs: &[Limb], len: usize, shift: u32) -> [Limb; N] {
      let mut value = [0; N];
      let mut i = 0;
      while i < len {
        value[i] = limbs[i] >> shift;
        // A shift of zero takes no bits from the limb above, and the shift by `B` bits would
        // overflow.
        if shift > 0 && i + 1 < len {
          value[i] |= limbs[i + 1] << (Limb::BITS - shift);
        }
        i += 1;
      }
      value
    }

    /// `value >> shift`. Requires `shift < B`.
    pub(crate) const fn shr<const N: usize>(value: &[Limb; N], shift: u32) -> [Limb; N] {
      // The bits taken from the next limb below would be shifted by `B` bits, which overflows.
      if shift == 0 {
        return *value;
      }
      let mut shifted = [0; N];
      let mut i = 0;
      while i < N {
        shifted[i] = value[i] >> shift;
        if i + 1 < N {
          shifted[i] |= value[i + 1] << (Limb::BITS - shift);
        }
        i += 1;
      }
      shifted
    }

    /// The limbs of the local buffer, at most a kibibyte and capped at `WORK_STACK`, in which
    /// kernels work for short operands of a storage whose arrays hold more: those short calls clear
    /// or allocate no arrays.
    pub(crate) const LOCAL_LIMBS: usize = $crate::LOCAL_WORK / LIMB_BYTES;

    /// Returns `true` when `arrays` arrays of `limbs` limbs exceed `WORK_STACK` bytes, saturating
    /// so wide sizes never wrap.
    #[cfg(any(feature = "std", feature = "alloc"))]
    pub(crate) const fn spills(arrays: usize, limbs: usize) -> bool {
      arrays.saturating_mul(limbs).saturating_mul(LIMB_BYTES) > $crate::WORK_STACK
    }

    /// Calls `body` with `need` zeroed limbs of working space: from the local buffer when it holds
    /// them, and otherwise from one zeroed heap allocation freed before this call returns.
    #[cfg(any(feature = "std", feature = "alloc"))]
    pub(crate) fn with_work<T>(need: usize, body: impl FnOnce(&mut [Limb]) -> T) -> T {
      if need <= LOCAL_LIMBS {
        let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
        body(local.split_at_mut(need).0)
      } else {
        let mut work: $crate::std::vec::Vec<Limb> = $crate::std::vec![0; need];
        body(&mut work)
      }
    }

    /// The limbs of working space that `div_rem_in` uses for a dividend of `ln` significant limbs
    /// and a divisor of `dn`: the dividend with the limb above it, the divisor, and, for a long
    /// divisor and a long quotient, the scratch of the division by halves, for a normalized
    /// dividend of `ln` or `ln + 1` limbs, which the shift decides.
    const fn div_rem_need(ln: usize, dn: usize, t: Thresholds) -> usize {
      let halves = if dn >= t.division_halves && ln >= dn + t.division_halves {
        larger(divide_by_halves_need(ln, dn, t), divide_by_halves_need(ln + 1, dn, t))
      } else {
        0
      };
      ln + 1 + dn + halves
    }

    /// The arrays of the storage that `div_rem` declares as its working space for a storage of `n`
    /// limbs: three hold the limbs of `div_rem_bound` below the storages where the division by
    /// halves runs, and stable Rust names no array of `2 * n + 1` limbs for a generic `n`; four
    /// from there.
    const fn div_rem_arrays(n: usize) -> usize {
      if n < 2 * THRESHOLDS.division_halves { 3 } else { 4 }
    }

    /// At least the limbs that `div_rem_in` uses for any two values of a storage of `n` limbs:
    /// none where no divisor has two limbs; a dividend and a divisor that fill the storage, below
    /// the storages where the division by halves runs; and four times `n` from there, which holds
    /// the halves' scratch too, at most 2.8 times the divisor. A closed form; it saturates.
    const fn div_rem_bound(n: usize, t: Thresholds) -> usize {
      if n < 2 {
        0
      } else if n < t.division_halves.saturating_mul(2) {
        n.saturating_mul(2).saturating_add(1)
      } else {
        n.saturating_mul(4)
      }
    }

    /// The `B` bits of `high * 2^B + low` that start `shift` bits below the top of `high`. Requires
    /// `shift < B`.
    const fn top_bits(high: Limb, low: Limb, shift: u32) -> Limb {
      // A shift of zero takes no bits from the limb below, and the shift by `B` bits would
      // overflow.
      if shift == 0 {
        high
      } else {
        high << shift | low >> (Limb::BITS - shift)
      }
    }

    /// Returns `true` if `lhs / rhs` takes the working space of `div_rem_in`, with `ln` and `dn`
    /// the significant limbs: a divisor of two limbs or more, by a longer dividend, or by a
    /// dividend of as many limbs whose top bit is `B / 2` bits or more above the divisor's. Every
    /// other division is `div_rem_short`'s.
    const fn div_rem_takes_work<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      ln: usize,
      dn: usize,
    ) -> bool {
      dn >= 2
        && (ln > dn
          || (ln == dn
            && rhs[dn - 1].leading_zeros() >= lhs[ln - 1].leading_zeros() + Limb::BITS / 2))
    }

    /// The quotient and the remainder of `lhs / rhs` where the division takes no working space,
    /// which `div_rem_takes_work` decides, with `ln` and `dn` the significant limbs: a zero divisor
    /// panics as native division does, a divisor of one limb divides as `div_rem_limb` does, a
    /// dividend below the divisor has the quotient zero, one of the divisor's bit length the
    /// quotient one, and one of as many limbs and fewer than `B / 2` bits more a quotient that one
    /// division of its top limbs gives.
    const fn div_rem_short<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      ln: usize,
      dn: usize,
    ) -> ([Limb; N], [Limb; N]) {
      // A zero divisor panics before `rhs[0]` is read, which no limbs would index out of bounds:
      // every divisor of no limbs is zero.
      if dn == 0 {
        panic!("attempt to divide by zero");
      }
      if dn == 1 {
        // The kernel needs two divisor limbs.
        let (quotient, remainder) = div_rem_limb_below(lhs, ln, rhs[0]);
        let mut wide = [0; N];
        wide[0] = remainder;
        return (quotient, wide);
      }
      if ln < dn {
        return ([0; N], *lhs);
      }
      // Here the dividend has as many limbs as the divisor, and fewer than `B / 2` bits more.
      let (dividend_zeros, divisor_zeros) =
        (lhs[ln - 1].leading_zeros(), rhs[dn - 1].leading_zeros());
      // A divisor of more bits is above the dividend; one of as many is above it when its limbs
      // are.
      if divisor_zeros < dividend_zeros
        || (divisor_zeros == dividend_zeros && matches!(cmp_below(lhs, rhs, dn), Ordering::Less))
      {
        return ([0; N], *lhs);
      }
      // A dividend of the divisor's bit length that is not below it is below twice the divisor: it
      // holds the divisor once, and the difference, which borrows nothing, is the remainder.
      if divisor_zeros == dividend_zeros {
        return (one(), overflowing_sub(lhs, rhs).0);
      }
      // A dividend fewer than `B / 2` bits longer has a quotient below `2^(B / 2)`. The `B` bits
      // from its top bit, divided by the divisor's at the same place, which have more than `B / 2`
      // bits, give it or one more, and the remainder is the dividend less that many divisors, on
      // the operands as they are: no reciprocal, no shifted copy and no working space.
      let mut estimate = top_bits(lhs[ln - 1], lhs[ln - 2], dividend_zeros)
        / top_bits(rhs[dn - 1], rhs[dn - 2], dividend_zeros);
      let mut remainder = *lhs;
      if submul_limb(&mut remainder, 0, rhs, dn, estimate) != 0 {
        // One divisor too many, which one addition gives back: its carry cancels the borrow.
        estimate -= 1;
        let carry = add_back(&mut remainder, 0, rhs.split_at(dn).0);
        debug_assert!(carry, "the add-back cancels the borrow");
      }
      let mut quotient = [0; N];
      quotient[0] = estimate;
      (quotient, remainder)
    }

    /// The quotient and the remainder of `lhs / rhs`, with `ln` and `dn` the significant limbs of
    /// `lhs` and `rhs`, computed in `work`, which holds at least `div_rem_need(ln, dn, t)` limbs
    /// and is written before it is read. Both operands are shifted left into it until the high bit
    /// of the divisor's top limb is set. A long divisor and a long quotient then divide by halves,
    /// after Burnikel and Ziegler, in the rest of `work`; the others by `divide_schoolbook`, each
    /// quotient limb from the top three limbs of its window by the three-by-two step of Möller and
    /// Granlund. The remainder is shifted back. Requires `dn >= 2` and `ln >= dn`, which a dividend
    /// that is not below the divisor has.
    const fn div_rem_in<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      ln: usize,
      dn: usize,
      work: &mut [Limb],
      t: Thresholds,
    ) -> ([Limb; N], [Limb; N]) {
      debug_assert!(
        work.len() >= div_rem_need(ln, dn, t),
        "the working space is short"
      );
      // The dividend's region has one limb above its significant ones, for the bits that the shift
      // moves there, the divisor's region follows it, and the division by halves takes the rest.
      let (np, rest) = work.split_at_mut(ln + 1);
      let (dp, scratch) = rest.split_at_mut(dn);
      // The shift drops only zero bits of the divisor.
      let shift = rhs[dn - 1].leading_zeros();
      let lost = shift_left_into(dp, rhs, dn, shift);
      debug_assert!(lost == 0, "normalization dropped divisor bits");
      let top = shift_left_into(np, lhs, ln, shift);
      np[ln] = top;
      // The limb above the significant ones joins the dividend only if the shift moved bits into
      // it: then the quotient's top limb is zero, and otherwise the kernel's first comparison gives
      // it.
      let nn = if top != 0 { ln + 1 } else { ln };
      let (np, _) = np.split_at_mut(nn);
      // One reciprocal serves every step: each part of the divisor that a step of the halves
      // divides by has the divisor's top two limbs.
      let v = reciprocal_pair(dp[dn - 1], dp[dn - 2]);
      let mut quotient = [0; N];
      // At most `N - 1`, since `nn <= N + 1` and `dn >= 2`.
      let qn = nn - dn;
      if dn >= t.division_halves && ln >= dn + t.division_halves {
        // The division by halves writes the quotient's limbs into the result, and returns its top
        // one.
        let high = divide_by_halves(quotient.split_at_mut(qn).0, np, dp, v, scratch, t);
        quotient[qn] = high;
      } else {
        let high = divide_schoolbook(np, dp, v);
        // The kernel leaves the quotient in the limbs that it frees, above the remainder.
        let mut j = 0;
        while j < qn {
          quotient[j] = np[dn + j];
          j += 1;
        }
        quotient[qn] = high;
      }
      (quotient, shift_right_from::<N>(np, dn, shift))
    }

    /// `div_rem_in` with `K` arrays of the storage as its working space, or, in a storage whose
    /// arrays hold more than the local buffer, with that buffer for operands whose need it holds.
    /// `div_rem` checks that `K` arrays hold every need of the width.
    const fn div_rem_on<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      ln: usize,
      dn: usize,
    ) -> ([Limb; N], [Limb; N]) {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } {
        let need = div_rem_need(ln, dn, THRESHOLDS);
        if need <= LOCAL_LIMBS {
          let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
          let (work, _) = local.split_at_mut(need);
          return div_rem_in(lhs, rhs, ln, dn, work, THRESHOLDS);
        }
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      div_rem_in(lhs, rhs, ln, dn, work.as_flattened_mut(), THRESHOLDS)
    }

    /// Quotient and remainder of `lhs / rhs`. A zero divisor panics, as native division does.
    ///
    /// A divisor of one significant limb divides as `div_rem_limb` does, a dividend below the
    /// divisor has the quotient zero, one of the divisor's bit length the quotient one, and one of
    /// as many limbs and fewer than `B / 2` bits more the quotient of its top limbs. Every other
    /// division is `div_rem_in`'s, in working space that this function declares: three arrays of
    /// the storage, or four from the storages where the division by halves runs, or a local
    /// buffer for short operands of a wide storage.
    pub(crate) const fn div_rem<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
    ) -> ([Limb; N], [Limb; N]) {
      let (ln, dn) = (significant_limbs(lhs), significant_limbs(rhs));
      if !div_rem_takes_work(lhs, rhs, ln, dn) {
        return div_rem_short(lhs, rhs, ln, dn);
      }
      // The arrays hold what any two values of this width need. The check is made once, here, where
      // the count of the arrays is chosen, and for every width that a build names: the function
      // that is given the arrays checks nothing, since the compiler may evaluate its constants for
      // a count that this width never takes. The `4` and the `3` of the calls are
      // `div_rem_arrays(N)`, which stable Rust cannot pass as a constant argument computed from a
      // generic `N`.
      const {
        assert!(div_rem_bound(N, THRESHOLDS) <= div_rem_arrays(N).saturating_mul(N))
      };
      if const { div_rem_arrays(N) == 4 } {
        div_rem_on::<N, 4>(lhs, rhs, ln, dn)
      } else {
        div_rem_on::<N, 3>(lhs, rhs, ln, dn)
      }
    }

    /// Quotient and remainder of `lhs / rhs`, placing working space according to `place`. A zero
    /// divisor panics before allocating working space, as native division does.
    pub(crate) fn div_rem_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      place: Work,
    ) -> ([Limb; N], [Limb; N]) {
      let (ln, dn) = (significant_limbs(lhs), significant_limbs(rhs));
      if !div_rem_takes_work(lhs, rhs, ln, dn) {
        return div_rem_short(lhs, rhs, ln, dn);
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { spills(div_rem_arrays(N), N) } {
        const {
          assert!(div_rem_bound(N, THRESHOLDS) <= div_rem_arrays(N).saturating_mul(N))
        };
        let need = div_rem_need(ln, dn, THRESHOLDS);
        return with_work(need, |work| div_rem_in(lhs, rhs, ln, dn, work, THRESHOLDS));
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      div_rem(lhs, rhs)
    }

    /// Returns `true` if `mode` rounds a quotient one step away from zero, given the magnitudes of
    /// the quotient and the remainder of a division rounded toward zero and of the divisor, and
    /// whether the dividend is negative. Requires `remainder < divisor`.
    pub(crate) const fn rounds_away<const N: usize>(
      quotient: &[Limb; N],
      remainder: &[Limb; N],
      divisor: &[Limb; N],
      negative: bool,
      mode: RoundingMode,
    ) -> bool {
      // `remainder < divisor`, so nothing borrows.
      let (rest, _) = overflowing_sub(divisor, remainder);
      rounding::increments(
        mode,
        negative,
        is_zero(remainder),
        cmp(remainder, &rest),
        quotient[0] % 2 == 1,
        matches!(mode, RoundingMode::Up05) && div_rem_limb(quotient, 5).1 == 0,
      )
    }

    /// `value / divisor` rounded to an integer with `mode`, the remainder of the division rounded
    /// toward zero, and whether `mode` rounded the quotient away from zero. Requires
    /// `divisor != 0`.
    pub(crate) const fn round_div<const N: usize>(
      value: &[Limb; N],
      divisor: &[Limb; N],
      mode: RoundingMode,
    ) -> ([Limb; N], [Limb; N], bool) {
      let (quotient, remainder) = div_rem(value, divisor);
      let away = rounds_away(&quotient, &remainder, divisor, false, mode);
      // Rounding away needs a nonzero remainder, so the divisor is at least 2 and the quotient at
      // most half of `value`: adding one does not overflow.
      let rounded = if away {
        overflowing_add(&quotient, &one()).0
      } else {
        quotient
      };
      (rounded, remainder, away)
    }

    /// Writes the decimal digits of `value` to the end of `buf`, without leading zeros (zero is a
    /// single `0`), and returns the index of the first digit. Requires `buf` to hold every digit
    /// of `value`, which `DIGITS_PER_LIMB * N` bytes do.
    pub(crate) const fn write_digits_into<const N: usize>(
      value: &[Limb; N],
      buf: &mut [u8],
    ) -> usize {
      let mut value = *value;
      let mut start = buf.len();
      // `10^MAX_STEP` as the division takes it, with its reciprocal, a constant.
      let (d, shift, v) = POW10_RECIPROCALS[MAX_STEP as usize - 1];
      // Divides off `MAX_STEP` digits at a time, least significant first.
      loop {
        let (quotient, mut chunk) =
          div_rem_limb_by(&value, significant_limbs(&value), d, shift, v);
        value = quotient;
        if is_zero(&value) {
          // The most significant chunk, without leading zeros.
          loop {
            start -= 1;
            buf[start] = b'0' + (chunk % 10) as u8;
            chunk /= 10;
            if chunk == 0 {
              return start;
            }
          }
        }
        // A less significant chunk has all `MAX_STEP` digits, including its leading zeros.
        let mut written = 0;
        while written < MAX_STEP {
          start -= 1;
          buf[start] = b'0' + (chunk % 10) as u8;
          chunk /= 10;
          written += 1;
        }
      }
    }

    /// `value * scale + chunk`. Requires a representable result.
    const fn append<const N: usize>(value: &[Limb; N], scale: Limb, chunk: Limb) -> [Limb; N] {
      let (appended, carry) = mul_add_limb(value, scale, chunk);
      debug_assert!(carry == 0, "appending digits overflowed");
      appended
    }

    /// Appends the ASCII digits in `bytes[start..end]` to `value`, computing `value * 10 + d` for
    /// each digit `d` and skipping every other byte, such as the separators `_` and `.`. Requires a
    /// representable result.
    pub(crate) const fn push_digits<const N: usize>(
      value: &[Limb; N],
      bytes: &[u8],
      start: usize,
      end: usize,
    ) -> [Limb; N] {
      let mut value = *value;
      // Gathers up to `MAX_STEP` digits in a limb and appends them with one multi-limb
      // multiplication. Each intermediate value is a prefix of the result, so it is representable
      // as well.
      let mut chunk: Limb = 0;
      let mut scale: Limb = 1;
      let mut i = start;
      while i < end {
        let byte = bytes[i];
        if byte.is_ascii_digit() {
          chunk = chunk * 10 + (byte - b'0') as Limb;
          scale *= 10;
          if scale == TEN_POW {
            value = append(&value, scale, chunk);
            chunk = 0;
            scale = 1;
          }
        }
        i += 1;
      }
      append(&value, scale, chunk)
    }

    /// The number of digits of `radix` that a `u64` gathers before they are appended: the largest
    /// `k` with `radix^k <= u64::MAX`, such as 63 for binary, 19 for decimal, 12 for radix 36 and 7
    /// for radix 256. Requires `2 <= radix <= 256`.
    #[inline]
    const fn chunk_digits(radix: u32) -> u32 {
      u64::MAX.ilog(radix as u64)
    }

    /// The value of the digit `byte` in `radix`, an ASCII digit or letter of either case below
    /// `radix`, as `char::to_digit` reads it, or `None` for every other byte. Requires
    /// `2 <= radix <= 36`.
    #[inline]
    const fn digit_value(byte: u8, radix: u32) -> Option<u32> {
      (byte as char).to_digit(radix)
    }

    /// `value * scale + add` modulo `2^(B * N)`, and what carried out of the top limb, which is
    /// below `2^64`.
    const fn mul_add_chunk<const N: usize>(
      value: &[Limb; N],
      scale: u64,
      add: u64,
    ) -> ([Limb; N], u64) {
      // A limb of 128 bits holds the factor and the addend.
      if Limb::BITS > 64 {
        let (product, carry) = mul_add_limb(value, scale as Limb, add as Limb);
        return (product, carry as u64);
      }
      let mut product = [0; N];
      let mut carry = add;
      let mut i = 0;
      while i < N {
        // At most `(2^B - 1) * (2^64 - 1) + 2^64 - 1 < 2^B * 2^64`, so it fits in a `u128`, and
        // the bits above the limb fit in a `u64`.
        let wide = value[i] as u128 * scale as u128 + carry as u128;
        product[i] = wide as Limb;
        // The shift by the 128 bits of the widest limb would overflow; that limb returned above.
        carry = match wide.checked_shr(Limb::BITS) {
          Some(high) => high as u64,
          None => 0,
        };
        i += 1;
      }
      (product, carry)
    }

    /// `value * scale + chunk` if it is at most `2^limit - 1`, or `2^limit` if `power`, and `None`
    /// otherwise. Requires `limit <= B * N`, and `limit < B * N` if `power`.
    pub(crate) const fn append_chunk<const N: usize>(
      value: &[Limb; N],
      scale: u64,
      chunk: u64,
      limit: u32,
      power: bool,
    ) -> Option<[Limb; N]> {
      match mul_add_chunk(value, scale, chunk) {
        (next, 0) if fits_bits(&next, limit) || (power && eq(&next, &pow2(limit))) => Some(next),
        _ => None,
      }
    }

    /// Parses `digits`, the digits of `radix` without a sign, and `_` separators if `UNDERSCORES`,
    /// as a magnitude of at most `2^limit - 1`, or of at most `2^limit` if `power`, with the errors
    /// of the native `from_str_radix` from the left: a byte that is not a digit of `radix` is
    /// `InvalidDigit`, unless the digits before it already exceed the limit, which is
    /// `PosOverflow`, or `NegOverflow` if `negative`. No digits are zero. Requires
    /// `2 <= radix <= 36` and `limit <= B * N`, and `limit < B * N` if `power`.
    ///
    /// The digits are gathered in a `u64` and appended `chunk_digits(radix)` at a time, each chunk
    /// with one pass over the limbs. The value only grows with each digit, so the limit checked
    /// after each chunk and before a byte that is not a digit gives the error that a check after
    /// each digit gives.
    pub(crate) const fn parse_magnitude<const N: usize, const UNDERSCORES: bool>(
      digits: &[u8],
      radix: u32,
      limit: u32,
      power: bool,
      negative: bool,
    ) -> Result<[Limb; N], ParseIntError> {
      let per_chunk = chunk_digits(radix);
      let mut value = [0; N];
      // The digits since the last append, `radix` to their number, and their number: the first
      // two stay at most `radix^per_chunk <= u64::MAX`.
      let (mut chunk, mut scale, mut count) = (0, 1, 0);
      let mut i = 0;
      while i < digits.len() {
        if UNDERSCORES && digits[i] == b'_' {
          i += 1;
          continue;
        }
        let digit = match digit_value(digits[i], radix) {
          Some(digit) => digit,
          // The digits before the byte decide whether an overflow came first.
          None => {
            return match append_chunk(&value, scale, chunk, limit, power) {
              Some(_) => Err(parse_errors::INVALID_DIGIT),
              None => Err(parse_errors::overflow(negative)),
            };
          }
        };
        chunk = chunk * radix as u64 + digit as u64;
        scale *= radix as u64;
        count += 1;
        if count == per_chunk {
          value = match append_chunk(&value, scale, chunk, limit, power) {
            Some(value) => value,
            None => return Err(parse_errors::overflow(negative)),
          };
          (chunk, scale, count) = (0, 1, 0);
        }
        i += 1;
      }
      match append_chunk(&value, scale, chunk, limit, power) {
        Some(value) => Ok(value),
        None => Err(parse_errors::overflow(negative)),
      }
    }

    /// Parses `src`, an optional `+` and the digits of `radix`, as a value of `bits` bits, with the
    /// errors of the native `from_str_radix`: `Empty` for no bytes, `InvalidDigit` for a lone sign,
    /// and those of [`parse_magnitude`] for the digits. A `-` is a byte that is not a digit, as for
    /// the native unsigned integers. Requires `2 <= radix <= 36` and `bits <= B * N`.
    pub(crate) const fn from_str_radix_bits<const N: usize>(
      src: &[u8],
      radix: u32,
      bits: u32,
    ) -> Result<[Limb; N], ParseIntError> {
      match src {
        [] => Err(parse_errors::EMPTY),
        [b'+' | b'-'] => Err(parse_errors::INVALID_DIGIT),
        [b'+', digits @ ..] => parse_magnitude::<N, false>(digits, radix, bits, false, false),
        digits => parse_magnitude::<N, false>(digits, radix, bits, false, false),
      }
    }

    /// The integer whose digits in `radix`, a byte each, are `digits`, most significant first if
    /// `big_endian` and least significant first otherwise, as a value of `bits` bits, or `None` if
    /// a digit is not below `radix` or the value is `2^bits` or more. No digits are zero. Requires
    /// `2 <= radix <= 256` and `bits <= B * N`.
    ///
    /// The digits are read from the most significant down, whatever the order of the slice, and
    /// appended `chunk_digits(radix)` at a time, as [`parse_magnitude`] appends them.
    pub(crate) const fn checked_read_digits<const N: usize>(
      digits: &[u8],
      big_endian: bool,
      radix: u32,
      bits: u32,
    ) -> Option<[Limb; N]> {
      let per_chunk = chunk_digits(radix);
      let mut value = [0; N];
      // The digits since the last append, `radix` to their number, and their number: the first
      // two stay at most `radix^per_chunk <= u64::MAX`.
      let (mut chunk, mut scale, mut count) = (0, 1, 0);
      let mut i = 0;
      while i < digits.len() {
        let digit = if big_endian {
          digits[i]
        } else {
          digits[digits.len() - 1 - i]
        };
        if digit as u32 >= radix {
          return None;
        }
        chunk = chunk * radix as u64 + digit as u64;
        scale *= radix as u64;
        count += 1;
        if count == per_chunk {
          value = match append_chunk(&value, scale, chunk, bits, false) {
            Some(value) => value,
            None => return None,
          };
          (chunk, scale, count) = (0, 1, 0);
        }
        i += 1;
      }
      append_chunk(&value, scale, chunk, bits, false)
    }

    /// Returns `true` if `value < 2^bits`: every bit at index `bits` or above is zero.
    pub(crate) const fn fits_bits<const N: usize>(value: &[Limb; N], bits: u32) -> bool {
      let mut i = (bits / Limb::BITS) as usize;
      if i >= N {
        return true;
      }
      // In the limb at index `bits / B`, only the bits below index `bits` may be set, and in the
      // limbs above it, none.
      if value[i] >> (bits % Limb::BITS) != 0 {
        return false;
      }
      i += 1;
      while i < N {
        if value[i] != 0 {
          return false;
        }
        i += 1;
      }
      true
    }

    /// `2^bits - 1`, the largest value of `bits` bits. Requires `bits <= B * N`.
    pub(crate) const fn max_of_bits<const N: usize>(bits: u32) -> [Limb; N] {
      let mut max = [0; N];
      let full = (bits / Limb::BITS) as usize;
      let mut i = 0;
      while i < full {
        max[i] = Limb::MAX;
        i += 1;
      }
      if full < N {
        // The shift is below `B`, so it does not overflow, and a shift of zero leaves the
        // limb zero.
        max[full] = (1 << (bits % Limb::BITS)) - 1;
      }
      max
    }

    /// `value` modulo `2^bits`: every bit at index `bits` or above cleared. Requires
    /// `bits <= B * N`.
    pub(crate) const fn zero_extend<const N: usize>(value: &[Limb; N], bits: u32) -> [Limb; N] {
      let mut extended = *value;
      let mut i = (bits / Limb::BITS) as usize;
      if i < N {
        // The shift is below `B`, so it does not overflow, and a shift of zero clears the limb.
        extended[i] &= (1 << (bits % Limb::BITS)) - 1;
        i += 1;
        while i < N {
          extended[i] = 0;
          i += 1;
        }
      }
      extended
    }

    /// `lhs + rhs` modulo `2^bits`, and whether the sum is `2^bits` or more. Requires
    /// `bits <= B * N` and both values below `2^bits`.
    pub(crate) const fn overflowing_add_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], bool) {
      let (raw, carry) = overflowing_add(lhs, rhs);
      (zero_extend(&raw, bits), carry || !fits_bits(&raw, bits))
    }

    /// `lhs - rhs` modulo `2^bits`, and whether `rhs > lhs`. Requires `bits <= B * N` and both
    /// values below `2^bits`.
    pub(crate) const fn overflowing_sub_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], bool) {
      let (raw, borrow) = overflowing_sub(lhs, rhs);
      (zero_extend(&raw, bits), borrow || !fits_bits(&raw, bits))
    }

    /// `lhs * rhs` modulo `2^bits`, and whether the product is `2^bits` or more. Requires
    /// `bits <= B * N` and both values below `2^bits`.
    pub(crate) const fn overflowing_mul_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], bool) {
      let (raw, overflow) = overflowing_mul(lhs, rhs);
      (zero_extend(&raw, bits), overflow || !fits_bits(&raw, bits))
    }

    /// `lhs * rhs` modulo `2^bits`, and whether the product is `2^bits` or more, placing working
    /// space according to `place`. Requires `bits <= B * N` and both values below `2^bits`.
    pub(crate) fn overflowing_mul_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> ([Limb; N], bool) {
      let (raw, overflow) = overflowing_mul_at(lhs, rhs, place);
      (zero_extend(&raw, bits), overflow || !fits_bits(&raw, bits))
    }

    /// `-value` modulo `2^bits`, and whether `value` is not zero. Requires `bits <= B * N` and
    /// `value` below `2^bits`.
    pub(crate) const fn overflowing_neg_bits<const N: usize>(
      value: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], bool) {
      let (raw, borrow) = overflowing_sub(&[0; N], value);
      (zero_extend(&raw, bits), borrow || !fits_bits(&raw, bits))
    }

    /// `lhs + rhs + carry` modulo `2^bits`, and whether the sum is `2^bits` or more. Requires
    /// `bits <= B * N` and both values below `2^bits`.
    pub(crate) const fn carrying_add_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      carry: bool,
      bits: u32,
    ) -> ([Limb; N], bool) {
      let (sum, overflow) = overflowing_add_bits(lhs, rhs, bits);
      if carry {
        // Adding one subtracts `2^bits - 1`, which is `-1` modulo `2^bits`, and overflows exactly
        // when the sum is `2^bits - 1`, which is when the subtraction does not borrow. At zero
        // bits, which hold no one, a carry always overflows.
        let (sum, borrow) = overflowing_sub_bits(&sum, &max_of_bits(bits), bits);
        (sum, overflow || !borrow)
      } else {
        (sum, overflow)
      }
    }

    /// `lhs - rhs - borrow` modulo `2^bits`, and whether the difference is negative. Requires
    /// `bits <= B * N` and both values below `2^bits`.
    pub(crate) const fn borrowing_sub_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      borrow: bool,
      bits: u32,
    ) -> ([Limb; N], bool) {
      let (difference, overflow) = overflowing_sub_bits(lhs, rhs, bits);
      if borrow {
        // Subtracting one adds `2^bits - 1`, which is `-1` modulo `2^bits`, and overflows exactly
        // when the difference is zero, which is when the addition does not carry. At zero bits,
        // which hold no one, a borrow always overflows.
        let (difference, carry) = overflowing_add_bits(&difference, &max_of_bits(bits), bits);
        (difference, overflow || !carry)
      } else {
        (difference, overflow)
      }
    }

    /// `lhs + rhs` modulo `2^bits`, with `rhs` read in two's complement, and where the exact sum
    /// lies relative to `0..2^bits`: `Less` if negative, `Equal` if below `2^bits`, and `Greater`
    /// if `2^bits` or more. Requires `bits <= B * N`, `lhs < 2^bits`, and `rhs` within the signed
    /// range of `bits` bits.
    pub(crate) const fn add_signed_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], Ordering) {
      let (sum, carry) = overflowing_add_bits(lhs, &zero_extend(rhs, bits), bits);
      let negative = limbs_fill(rhs, true) != 0;
      let order = match (carry, negative) {
        (false, true) => Ordering::Less,
        (true, false) => Ordering::Greater,
        _ => Ordering::Equal,
      };
      (sum, order)
    }

    /// `lhs - rhs` modulo `2^bits`, with `rhs` read in two's complement, and where the exact
    /// difference lies relative to `0..2^bits`, as [`add_signed_bits`] reports the sum. Requires
    /// `bits <= B * N`, `lhs < 2^bits`, and `rhs` within the signed range of `bits` bits.
    pub(crate) const fn sub_signed_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], Ordering) {
      let (difference, borrow) = overflowing_sub_bits(lhs, &zero_extend(rhs, bits), bits);
      let negative = limbs_fill(rhs, true) != 0;
      let order = match (borrow, negative) {
        (false, true) => Ordering::Greater,
        (true, false) => Ordering::Less,
        _ => Ordering::Equal,
      };
      (difference, order)
    }

    /// `lhs - rhs` as a two's complement integer of `bits` bits, sign-extended to `N` limbs, or
    /// `None` if it is outside the signed range of `bits` bits. Requires `bits <= B * N` and both
    /// values below `2^bits`.
    pub(crate) const fn checked_signed_diff_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> Option<[Limb; N]> {
      let (raw, borrow) = overflowing_sub_bits(lhs, rhs, bits);
      let difference = cast_signed_bits(&raw, bits);
      if (limbs_fill(&difference, true) != 0) == borrow {
        Some(difference)
      } else {
        None
      }
    }

    /// The limb at `index` of the `2 * N` limbs `low` and `high`, the low ones first, or zero
    /// beyond them.
    #[inline]
    const fn pair_limb<const N: usize>(low: &[Limb; N], high: &[Limb; N], index: usize) -> Limb {
      if index < N {
        low[index]
      } else if index - N < N {
        high[index - N]
      } else {
        0
      }
    }

    /// The bits of the `2 * N` limbs `low` and `high`, the low ones first, from index `shift` up,
    /// in `N` limbs. Requires `shift <= B * N`.
    const fn shift_right_pair<const N: usize>(
      low: &[Limb; N],
      high: &[Limb; N],
      shift: u32,
    ) -> [Limb; N] {
      // `shift / B` is at most `N`, which a `usize` holds.
      let limbs = (shift / Limb::BITS) as usize;
      let bits = shift % Limb::BITS;
      let mut shifted = [0; N];
      let mut i = 0;
      while i < N {
        shifted[i] = pair_limb(low, high, i + limbs) >> bits;
        // The low bits of the limb above, as in `shift_right`.
        if bits > 0 {
          shifted[i] |= pair_limb(low, high, i + limbs + 1) << (Limb::BITS - bits);
        }
        i += 1;
      }
      shifted
    }

    /// The value of the `2 * N` limbs `low` and `high`, the low ones first, split at bit `bits`:
    /// the value modulo `2^bits`, and the value divided by `2^bits`, rounded down, each in `N`
    /// limbs. Requires `bits <= B * N` and the value to be below `2^(2 * bits)`, or to have
    /// `2 * bits` bits in two's complement, whose quotient the second array then holds in two's
    /// complement. At the full width the limbs are returned as they are, and at zero bits the only
    /// such value, zero, is split into two zeros.
    pub(crate) const fn split_bits<const N: usize>(
      low: &[Limb; N],
      high: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], [Limb; N]) {
      // The quotient is read from the pair limb by limb, rather than as `low >> bits` and
      // `high << (B * N - bits)`: `B * N` can be more than a `u32` holds.
      (zero_extend(low, bits), shift_right_pair(low, high, bits))
    }

    /// The `2 * N` limbs `low` and `high`, the low ones first, with `addend` added to them: the
    /// carry out of `low` goes into `high`. Requires the sum to be below `2^(2 * B * N)`.
    const fn add_to_pair<const N: usize>(
      low: &[Limb; N],
      high: &[Limb; N],
      addend: &[Limb; N],
    ) -> ([Limb; N], [Limb; N]) {
      let (low, carry) = overflowing_add(low, addend);
      if carry {
        // One more is the array of all ones less: that array is `-1` modulo `2^(B * N)`, and it
        // needs no limb 0 to be written, which no limbs have.
        (low, overflowing_sub(high, &[Limb::MAX; N]).0)
      } else {
        (low, *high)
      }
    }

    /// `lhs * rhs + carry` as two values of `bits` bits, the low one first: the sum modulo
    /// `2^bits`, and the sum divided by `2^bits`. Requires `bits <= B * N` and the three values
    /// below `2^bits`, so that the sum is below `2^(2 * bits)`.
    pub(crate) const fn carrying_mul_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      carry: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], [Limb; N]) {
      let (low, high) = widening_mul(lhs, rhs);
      let (low, high) = add_to_pair(&low, &high, carry);
      split_bits(&low, &high, bits)
    }

    /// `lhs * rhs + carry + add` as two values of `bits` bits, as [`carrying_mul_bits`] gives
    /// `lhs * rhs + carry`. Requires `bits <= B * N` and the four values below `2^bits`, so that
    /// the sum is below `2^(2 * bits)`.
    pub(crate) const fn carrying_mul_add_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      carry: &[Limb; N],
      add: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], [Limb; N]) {
      let (low, high) = widening_mul(lhs, rhs);
      let (low, high) = add_to_pair(&low, &high, carry);
      let (low, high) = add_to_pair(&low, &high, add);
      split_bits(&low, &high, bits)
    }

    /// `lhs * rhs + carry` as two values of `bits` bits, the low one first, placing working space
    /// according to `place`. Requires `bits <= B * N` and the three values below `2^bits`.
    pub(crate) fn carrying_mul_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      carry: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> ([Limb; N], [Limb; N]) {
      let (low, high) = widening_mul_at(lhs, rhs, place);
      let (low, high) = add_to_pair(&low, &high, carry);
      split_bits(&low, &high, bits)
    }

    /// `lhs * rhs + carry + add` as two values of `bits` bits, placing working space according to
    /// `place`. Requires `bits <= B * N` and the four values below `2^bits`.
    pub(crate) fn carrying_mul_add_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      carry: &[Limb; N],
      add: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> ([Limb; N], [Limb; N]) {
      let (low, high) = widening_mul_at(lhs, rhs, place);
      let (low, high) = add_to_pair(&low, &high, carry);
      let (low, high) = add_to_pair(&low, &high, add);
      split_bits(&low, &high, bits)
    }

    /// `lhs & rhs`.
    pub(crate) const fn and<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> [Limb; N] {
      let mut result = [0; N];
      let mut i = 0;
      while i < N {
        result[i] = lhs[i] & rhs[i];
        i += 1;
      }
      result
    }

    /// `lhs ^ rhs`.
    pub(crate) const fn xor<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> [Limb; N] {
      let mut result = [0; N];
      let mut i = 0;
      while i < N {
        result[i] = lhs[i] ^ rhs[i];
        i += 1;
      }
      result
    }

    /// `lhs | rhs`.
    pub(crate) const fn or<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> [Limb; N] {
      let mut result = [0; N];
      let mut i = 0;
      while i < N {
        result[i] = lhs[i] | rhs[i];
        i += 1;
      }
      result
    }

    /// `!value` modulo `2^bits`: every bit below index `bits` flipped. Requires `bits <= B * N` and
    /// `value < 2^bits`.
    #[inline]
    pub(crate) const fn not_bits<const N: usize>(value: &[Limb; N], bits: u32) -> [Limb; N] {
      xor(value, &max_of_bits(bits))
    }

    /// `value << shift` modulo `2^(B * N)`, zero for `shift >= B * N`.
    pub(crate) const fn shift_left<const N: usize>(value: &[Limb; N], shift: u32) -> [Limb; N] {
      let whole = shift / Limb::BITS;
      // The offset is compared before it is narrowed to `usize`, which can have fewer bits than
      // `u32`.
      if whole as u64 >= N as u64 {
        return [0; N];
      }
      let limbs = whole as usize;
      let bits = shift % Limb::BITS;
      let mut shifted = [0; N];
      let mut i = N;
      while i > limbs {
        i -= 1;
        let source = i - limbs;
        shifted[i] = value[source] << bits;
        // The top `bits` bits of the limb below: a shift by zero bits takes none, and the shift by
        // `B - bits` would overflow there.
        if bits > 0 && source > 0 {
          shifted[i] |= value[source - 1] >> (Limb::BITS - bits);
        }
      }
      shifted
    }

    /// `value >> shift`, zero for `shift >= B * N`.
    pub(crate) const fn shift_right<const N: usize>(value: &[Limb; N], shift: u32) -> [Limb; N] {
      let whole = shift / Limb::BITS;
      // The offset is compared before it is narrowed to `usize`, which can have fewer bits than
      // `u32`.
      if whole as u64 >= N as u64 {
        return [0; N];
      }
      let limbs = whole as usize;
      let bits = shift % Limb::BITS;
      let mut shifted = [0; N];
      let mut i = 0;
      while i + limbs < N {
        let source = i + limbs;
        shifted[i] = value[source] >> bits;
        // The low bits of the limb above, as in `shift_left`.
        if bits > 0 && source + 1 < N {
          shifted[i] |= value[source + 1] << (Limb::BITS - bits);
        }
        i += 1;
      }
      shifted
    }

    /// The number of ones in `value`. Requires it to be below `2^32`, as it is in every value of a
    /// width.
    pub(crate) const fn count_ones<const N: usize>(value: &[Limb; N]) -> u32 {
      let mut count = 0;
      let mut i = 0;
      while i < N {
        count += value[i].count_ones();
        i += 1;
      }
      count
    }

    /// The number of ones in `value`, a value of `bits` bits, which has none above them.
    #[inline]
    pub(crate) const fn count_ones_bits<const N: usize>(value: &[Limb; N], _bits: u32) -> u32 {
      count_ones(value)
    }

    /// The index of the lowest one of `value`, or `None` for zero. Requires that index to be below
    /// `2^32`, as it is in every value of a width.
    pub(crate) const fn lowest_one<const N: usize>(value: &[Limb; N]) -> Option<u32> {
      let mut i = 0;
      while i < N {
        if value[i] != 0 {
          return Some(i as u32 * Limb::BITS + value[i].trailing_zeros());
        }
        i += 1;
      }
      None
    }

    /// The index of the highest one of `value`, or `None` for zero: a value of `bits` bits has none
    /// above them, so the width does not change it.
    #[inline]
    pub(crate) const fn highest_one_bits<const N: usize>(
      value: &[Limb; N],
      _bits: u32,
    ) -> Option<u32> {
      checked_ilog2(value)
    }

    /// The number of zeros of `value` from bit `bits - 1` down to its highest one, or `bits` for
    /// zero. Requires `bits <= B * N` and `value < 2^bits`.
    pub(crate) const fn leading_zeros_bits<const N: usize>(value: &[Limb; N], bits: u32) -> u32 {
      match checked_ilog2(value) {
        Some(log) => bits - 1 - log,
        None => bits,
      }
    }

    /// The number of zeros of `value` below its lowest one, or `bits` for zero. Requires
    /// `value < 2^bits`.
    pub(crate) const fn trailing_zeros_bits<const N: usize>(value: &[Limb; N], bits: u32) -> u32 {
      match lowest_one(value) {
        Some(index) => index,
        None => bits,
      }
    }

    /// The number of ones of `value` from bit `bits - 1` down, the leading zeros of its complement
    /// in `bits` bits. Requires `bits <= B * N` and `value < 2^bits`.
    #[inline]
    pub(crate) const fn leading_ones_bits<const N: usize>(value: &[Limb; N], bits: u32) -> u32 {
      leading_zeros_bits(&not_bits(value, bits), bits)
    }

    /// The number of ones of `value` from bit 0 up, the trailing zeros of its complement in `bits`
    /// bits. Requires `bits <= B * N` and `value < 2^bits`.
    #[inline]
    pub(crate) const fn trailing_ones_bits<const N: usize>(value: &[Limb; N], bits: u32) -> u32 {
      trailing_zeros_bits(&not_bits(value, bits), bits)
    }

    /// `value` with only its highest one, or zero for zero.
    pub(crate) const fn isolate_highest_one_bits<const N: usize>(
      value: &[Limb; N],
      _bits: u32,
    ) -> [Limb; N] {
      match checked_ilog2(value) {
        Some(log) => pow2(log),
        None => [0; N],
      }
    }

    /// `value` with only its lowest one, or zero for zero.
    pub(crate) const fn isolate_lowest_one_bits<const N: usize>(
      value: &[Limb; N],
      _bits: u32,
    ) -> [Limb; N] {
      match lowest_one(value) {
        Some(index) => pow2(index),
        None => [0; N],
      }
    }

    /// The bits of `value` below index `bits` in reverse order: bit `i` moves to bit
    /// `bits - 1 - i`. Requires `bits <= B * N` and `value < 2^bits`.
    pub(crate) const fn reverse_bits_bits<const N: usize>(
      value: &[Limb; N],
      bits: u32,
    ) -> [Limb; N] {
      // The limbs that hold the width, reversed limb by limb and bit by bit, hold the pattern
      // reversed above `gap` zero bits, those that the top limb holds above the width.
      let limbs = bits.div_ceil(Limb::BITS) as usize;
      let mut reversed = [0; N];
      let mut i = 0;
      while i < limbs {
        reversed[i] = value[limbs - 1 - i].reverse_bits();
        i += 1;
      }
      let gap = (Limb::BITS - bits % Limb::BITS) % Limb::BITS;
      shr(&reversed, gap)
    }

    /// `value` rotated left by `n` places within `bits` bits: the bits shifted out past bit
    /// `bits - 1` come back at bit 0. Requires `bits <= B * N` and `value < 2^bits`.
    pub(crate) const fn rotate_left_bits<const N: usize>(
      value: &[Limb; N],
      n: u32,
      bits: u32,
    ) -> [Limb; N] {
      // Zero bits hold only zero, which no rotation changes, and take no remainder by zero.
      if bits == 0 {
        return *value;
      }
      let amount = n % bits;
      if amount == 0 {
        return *value;
      }
      let rotated = or(&shift_left(value, amount), &shift_right(value, bits - amount));
      zero_extend(&rotated, bits)
    }

    /// `value` rotated right by `n` places within `bits` bits, the left rotation by the rest of the
    /// width. Requires `bits <= B * N` and `value < 2^bits`.
    pub(crate) const fn rotate_right_bits<const N: usize>(
      value: &[Limb; N],
      n: u32,
      bits: u32,
    ) -> [Limb; N] {
      if bits == 0 {
        return *value;
      }
      match n % bits {
        0 => *value,
        amount => rotate_left_bits(value, bits - amount, bits),
      }
    }

    /// `value << (rhs % bits)` modulo `2^bits`, and whether `rhs >= bits`, as the native
    /// `overflowing_shl` gives them for its width; zero bits overflow on every amount. Requires
    /// `bits <= B * N` and `value < 2^bits`.
    pub(crate) const fn overflowing_shl_bits<const N: usize>(
      value: &[Limb; N],
      rhs: u32,
      bits: u32,
    ) -> ([Limb; N], bool) {
      // Zero bits hold only zero, and take no remainder by zero.
      if bits == 0 {
        return ([0; N], true);
      }
      let amount = if rhs < bits { rhs } else { rhs % bits };
      (zero_extend(&shift_left(value, amount), bits), rhs >= bits)
    }

    /// `value >> (rhs % bits)`, and whether `rhs >= bits`, as [`overflowing_shl_bits`] gives them.
    /// Requires `bits <= B * N` and `value < 2^bits`.
    pub(crate) const fn overflowing_shr_bits<const N: usize>(
      value: &[Limb; N],
      rhs: u32,
      bits: u32,
    ) -> ([Limb; N], bool) {
      if bits == 0 {
        return ([0; N], true);
      }
      let amount = if rhs < bits { rhs } else { rhs % bits };
      (shift_right(value, amount), rhs >= bits)
    }

    /// `value << rhs` modulo `2^bits`, which is zero for `rhs >= bits`. Requires `bits <= B * N`.
    #[inline]
    pub(crate) const fn unbounded_shl_bits<const N: usize>(
      value: &[Limb; N],
      rhs: u32,
      bits: u32,
    ) -> [Limb; N] {
      zero_extend(&shift_left(value, rhs), bits)
    }

    /// `value >> rhs`, which is zero for `rhs >= bits`: a value of `bits` bits has no one above
    /// them, so the width does not change it.
    #[inline]
    pub(crate) const fn unbounded_shr_bits<const N: usize>(
      value: &[Limb; N],
      rhs: u32,
      _bits: u32,
    ) -> [Limb; N] {
      shift_right(value, rhs)
    }

    /// `value << rhs` if `rhs < bits` and the shift moves no one out of `bits` bits, so that
    /// `>> rhs` gives `value` back, or `None` otherwise. Requires `bits <= B * N` and
    /// `value < 2^bits`.
    pub(crate) const fn shl_exact_bits<const N: usize>(
      value: &[Limb; N],
      rhs: u32,
      bits: u32,
    ) -> Option<[Limb; N]> {
      if rhs < bits && rhs <= leading_zeros_bits(value, bits) {
        Some(shift_left(value, rhs))
      } else {
        None
      }
    }

    /// `value >> rhs` if `rhs < bits` and the shift moves no one out, so that `<< rhs` gives
    /// `value` back, or `None` otherwise. Requires `value < 2^bits`.
    pub(crate) const fn shr_exact_bits<const N: usize>(
      value: &[Limb; N],
      rhs: u32,
      bits: u32,
    ) -> Option<[Limb; N]> {
      if rhs < bits && rhs <= trailing_zeros_bits(value, bits) {
        Some(shift_right(value, rhs))
      } else {
        None
      }
    }

    /// `value`, a pattern of `bits` bits, read in two's complement: every bit at index `bits` or
    /// above set to bit `bits - 1`, or zero for zero bits. Requires `bits <= B * N` and
    /// `value < 2^bits`.
    pub(crate) const fn cast_signed_bits<const N: usize>(
      value: &[Limb; N],
      bits: u32,
    ) -> [Limb; N] {
      if bits == 0 {
        return [0; N];
      }
      let top = bits - 1;
      if (value[(top / Limb::BITS) as usize] >> (top % Limb::BITS)) & 1 == 1 {
        // The bits from index `bits` up, every bit that `max_of_bits` leaves clear.
        or(value, &xor(&max_of_bits(bits), &[Limb::MAX; N]))
      } else {
        *value
      }
    }

    /// `value` as the two's complement integer of `bits` bits, or the largest one,
    /// `2^(bits - 1) - 1`, if `value` is above it, which is when bit `bits - 1` is set; zero bits
    /// hold only zero. Requires `bits <= B * N` and `value < 2^bits`.
    pub(crate) const fn saturating_cast_signed_bits<const N: usize>(
      value: &[Limb; N],
      bits: u32,
    ) -> [Limb; N] {
      if bit(value, bits.wrapping_sub(1), bits) {
        // The largest value in two's complement has every bit below the sign bit: the complement
        // of the sign bit alone, which is the highest one of `value`.
        cast_signed_bits(&not_bits(&isolate_highest_one_bits(value, bits), bits), bits)
      } else {
        cast_signed_bits(value, bits)
      }
    }

    /// The bit at `index` of `value`, or `false` for `index >= bits`. Requires `bits <= B * N`.
    pub(crate) const fn bit<const N: usize>(value: &[Limb; N], index: u32, bits: u32) -> bool {
      index < bits && (value[(index / Limb::BITS) as usize] >> (index % Limb::BITS)) & 1 == 1
    }

    /// `value` with the bit at `index` set if `set`, and cleared otherwise, or `None` for
    /// `index >= bits`. Requires `bits <= B * N`.
    pub(crate) const fn with_bit<const N: usize>(
      value: &[Limb; N],
      index: u32,
      set: bool,
      bits: u32,
    ) -> Option<[Limb; N]> {
      if index >= bits {
        return None;
      }
      let mut changed = *value;
      let limb = (index / Limb::BITS) as usize;
      let mask: Limb = 1 << (index % Limb::BITS);
      if set {
        changed[limb] |= mask;
      } else {
        changed[limb] &= !mask;
      }
      Some(changed)
    }

    /// `2^exp`. Requires `exp < B * N`.
    pub(crate) const fn pow2<const N: usize>(exp: u32) -> [Limb; N] {
      let mut power = [0; N];
      power[(exp / Limb::BITS) as usize] = 1 << (exp % Limb::BITS);
      power
    }

    /// `value` in limbs. Requires `value < 2^(B * N)`.
    const fn from_u32<const N: usize>(value: u32) -> [Limb; N] {
      let mut limbs = [0; N];
      let mut rest = value;
      let mut i = 0;
      while rest != 0 {
        limbs[i] = rest as Limb;
        // A limb of 32 bits or more takes all of `value`, which a shift by the width of the limb
        // would overflow.
        rest = match rest.checked_shr(Limb::BITS) {
          Some(rest) => rest,
          None => 0,
        };
        i += 1;
      }
      limbs
    }

    /// The base-2 logarithm of `value` rounded down, the index of its highest set bit, or `None`
    /// for zero. Requires that index to be below `2^32`, as it is in every value of a width.
    pub(crate) const fn checked_ilog2<const N: usize>(value: &[Limb; N]) -> Option<u32> {
      match top_limb(value) {
        Some(i) => Some(i as u32 * Limb::BITS + value[i].ilog2()),
        None => None,
      }
    }

    /// `floor(log10(2) * 2^64)`.
    const LOG10_2: u128 = 0x4d10_4d42_7de7_fbcc;

    /// The base-10 logarithm of `value` rounded down, or `None` for zero.
    pub(crate) const fn checked_ilog10<const N: usize>(value: &[Limb; N]) -> Option<u32> {
      let log2 = match checked_ilog2(value) {
        Some(log2) => log2,
        None => return None,
      };
      // With `e = floor(log2 * log10(2))`, `10^e <= 2^log2 <= value < 2^(log2 + 1) < 10^(e + 2)`,
      // so the logarithm is `e` or `e + 1`. The estimate is `e` or `e - 1`: the error of `LOG10_2`
      // times `log2 < 2^32` is below `2^-32`. No more than two products by powers of ten correct
      // it, and none divides.
      let mut log = ((log2 as u128 * LOG10_2) >> 64) as u32;
      while matches!(checked_mul_pow10(&one(), log + 1), Some(power) if le(&power, value)) {
        log += 1;
      }
      Some(log)
    }

    /// The logarithm of `value` to the base `base`, rounded down, or `None` if `value` is zero or
    /// `base` is below 2.
    pub(crate) const fn checked_ilog<const N: usize>(
      value: &[Limb; N],
      base: &[Limb; N],
    ) -> Option<u32> {
      let (log2, base_log2) = match (checked_ilog2(value), checked_ilog2(base)) {
        (Some(log2), Some(base_log2)) if base_log2 >= 1 => (log2, base_log2),
        _ => return None,
      };
      if matches!(cmp(value, base), Ordering::Less) {
        return Some(0);
      }
      // A power of two, `2^k`: the logarithm `m` has `k * m <= log2 < k * (m + 1)`.
      if eq(base, &pow2(base_log2)) {
        return Some(log2 / base_log2);
      }
      let mut ten = [0; N];
      ten[0] = 10;
      if eq(base, &ten) {
        return checked_ilog10(value);
      }
      // The power of the base reached, and its exponent, the logarithm once no further product
      // stays at most `value`.
      let mut power = one::<N>();
      let mut log = 0;
      if base_log2 < Limb::BITS {
        // A base of one limb, `b`, which is neither 2 nor 10 here: products by `b^m`, the largest
        // power of `b` in a limb, and then by `b`, each a product by one limb.
        let b = base[0];
        let m = Limb::MAX.ilog(b);
        let (mut factor, mut exp) = (b.pow(m), m);
        loop {
          match mul_add_limb(&power, factor, 0) {
            (product, 0) if le(&product, value) => {
              power = product;
              log += exp;
            }
            _ if exp > 1 => (factor, exp) = (b, 1),
            _ => return Some(log),
          }
        }
      }
      // A wider base, of at least `B` bits: at most `N` products.
      loop {
        match overflowing_mul(&power, base) {
          (product, false) if le(&product, value) => {
            power = product;
            log += 1;
          }
          _ => return Some(log),
        }
      }
    }

    /// `(lhs + rhs) / 2` rounded down, which cannot overflow.
    pub(crate) const fn midpoint<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> [Limb; N] {
      // `lhs + rhs = 2 * (lhs & rhs) + (lhs ^ rhs)`.
      overflowing_add(&and(lhs, rhs), &shr(&xor(lhs, rhs), 1)).0
    }

    /// `|lhs - rhs|`.
    pub(crate) const fn abs_diff<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> [Limb; N] {
      if matches!(cmp(lhs, rhs), Ordering::Less) {
        overflowing_sub(rhs, lhs).0
      } else {
        overflowing_sub(lhs, rhs).0
      }
    }

    /// A 2-by-2 cofactor matrix of `simulate`, with positive entries up to `u64::MAX`, and the
    /// number of Euclidean quotient steps that produced it.
    #[derive(Clone, Copy)]
    struct Cofactors {
      u1: u64,
      v1: u64,
      u2: u64,
      v2: u64,
      steps: u32,
    }

    /// `x * c + carry` as `(low, high)` where `low` is a limb and `high` fits in `u64`: at most
    /// `(2^B - 1) * (2^64 - 1) + (2^64 - 1) = 2^B * (2^64 - 1) < 2^B * 2^64`.
    #[inline]
    const fn mul_cofactor(x: Limb, c: u64, carry: u64) -> (Limb, u64) {
      if Limb::BITS <= 64 {
        let wide = x as u128 * c as u128 + carry as u128;
        // Shifting a `u128` by 128 bits in the `u128` limb module would fail the compiler's
        // constant shift check, even though that module takes the `else` branch below.
        let high = match wide.checked_shr(Limb::BITS) {
          Some(high) => high as u64,
          None => 0,
        };
        (wide as Limb, high)
      } else {
        let (low, high) = $carrying_mul_add(x, c as Limb, carry as Limb, 0);
        (low, high as u64)
      }
    }

    /// Greatest common divisor of `a` and `b` in `u128`, by Stein's binary algorithm.
    const fn gcd_u128(mut a: u128, mut b: u128) -> u128 {
      if a == 0 {
        return b;
      }
      if b == 0 {
        return a;
      }
      let (za, zb) = (a.trailing_zeros(), b.trailing_zeros());
      let shift = if za < zb { za } else { zb };
      a >>= za;
      b >>= zb;
      while a != b {
        if a < b {
          (a, b) = (b, a);
        }
        a -= b;
        a >>= a.trailing_zeros();
      }
      a << shift
    }

    /// Places `value` (`< 2^(B * N)`) into `N` limbs using its low and high 64-bit words.
    #[inline]
    const fn from_u128<const N: usize>(value: u128) -> [Limb; N] {
      let mut out = [0; N];
      set_word(&mut out, 0, value as u64);
      set_word(&mut out, 1, (value >> 64) as u64);
      out
    }

    /// Reads a slice whose bit width is at most 128 bits into a `u128`.
    #[inline]
    const fn slice_to_u128(limbs: &[Limb]) -> u128 {
      debug_assert!(
        (Limb::BITS as usize).saturating_mul(limbs.len()) <= 128,
        "slice exceeds 128 bits"
      );
      let mut value: u128 = 0;
      let mut i = 0;
      while i < limbs.len() {
        value |= (limbs[i] as u128) << (Limb::BITS * i as u32);
        i += 1;
      }
      value
    }

    /// The number of significant limbs of `limbs`: the index above its highest nonzero limb.
    #[inline]
    pub(crate) const fn slice_significant(limbs: &[Limb]) -> usize {
      let mut n = limbs.len();
      while n > 0 && limbs[n - 1] == 0 {
        n -= 1;
      }
      n
    }

    /// Compares two trimmed slices (`ap` and `bp` with nonzero top limbs when non-empty).
    const fn cmp_slices(ap: &[Limb], bp: &[Limb]) -> Ordering {
      if ap.len() < bp.len() {
        return Ordering::Less;
      }
      if ap.len() > bp.len() {
        return Ordering::Greater;
      }
      let mut i = ap.len();
      while i > 0 {
        i -= 1;
        if ap[i] < bp[i] {
          return Ordering::Less;
        }
        if ap[i] > bp[i] {
          return Ordering::Greater;
        }
      }
      Ordering::Equal
    }

    /// The 128 bits of `limbs` starting at bit `offset`, padded with zeros above `limbs`.
    const fn window(limbs: &[Limb], offset: u32) -> u128 {
      let whole = offset / Limb::BITS;
      if whole as u64 >= limbs.len() as u64 {
        return 0;
      }
      let mut idx = whole as usize;
      let bits = offset % Limb::BITS;
      let mut acc: u128 = 0;
      let mut filled: u32 = 0;
      if bits > 0 {
        acc = (limbs[idx] >> bits) as u128;
        filled = Limb::BITS - bits;
        idx += 1;
      }
      while filled < 128 && idx < limbs.len() {
        acc |= (limbs[idx] as u128) << filled;
        filled += Limb::BITS;
        idx += 1;
      }
      acc
    }

    /// Simulates Euclidean steps on the 128-bit prefixes `a1` and `a2` (Lehmer's reduction with
    /// Collins' single-test stopping condition when `!exact`, or exact steps on values up to 128
    /// bits when `exact`), keeping cofactors within `u64`.
    const fn simulate(mut a1: u128, mut a2: u128, exact: bool) -> Cofactors {
      let (mut u1, mut u2): (u64, u64) = (1, 0);
      let (mut v1, mut v2): (u64, u64) = (0, 1);
      let mut steps: u32 = 0;
      while a2 != 0 {
        let (q, r) = if a1 < a2 {
          (0, a1)
        } else {
          let d1 = a1 - a2;
          if d1 < a2 {
            (1, d1)
          } else {
            let d2 = d1 - a2;
            if d2 < a2 {
              (2, d2)
            } else {
              let d3 = d2 - a2;
              if d3 < a2 {
                (3, d3)
              } else {
                (a1 / a2, a1 % a2)
              }
            }
          }
        };
        if q > u64::MAX as u128 {
          break;
        }
        // `u1 + q * u2 <= (2^64 - 1) + (2^64 - 1)^2 = 2^128 - 2^64 < 2^128`.
        let nu = u1 as u128 + q * u2 as u128;
        let nv = v1 as u128 + q * v2 as u128;
        if nu > u64::MAX as u128 || nv > u64::MAX as u128 {
          break;
        }
        if !exact && (r < nv || a2 - r < v2 as u128 + nv) {
          break;
        }
        a1 = a2;
        a2 = r;
        u1 = u2;
        u2 = nu as u64;
        v1 = v2;
        v2 = nv as u64;
        steps += 1;
      }
      Cofactors { u1, v1, u2, v2, steps }
    }

    /// `lhs - rhs - borrow` in a limb, and whether it borrowed.
    #[inline]
    const fn sub_with_borrow(lhs: Limb, rhs: Limb, borrow: bool) -> (Limb, bool) {
      let (partial, first) = lhs.overflowing_sub(rhs);
      let (diff, second) = partial.overflowing_sub(borrow as Limb);
      (diff, first || second)
    }

    /// Applies the cofactor matrix `m` (of even step count if `even`) in place to `a` and `b` of
    /// equal length: `(u1 * a - v1 * b, v2 * b - u2 * a)` when `even`, and the negated signs when
    /// odd.
    const fn apply_matrix(a: &mut [Limb], b: &mut [Limb], m: Cofactors, even: bool) {
      debug_assert!(a.len() == b.len(), "matrix operands differ in length");
      let (mut ca1, mut cb1, mut ca2, mut cb2): (u64, u64, u64, u64) = (0, 0, 0, 0);
      let (mut ba, mut bb) = (false, false);
      let mut i = 0;
      while i < a.len() {
        let (ai, bi) = (a[i], b[i]);
        let (ua1, next_ca1) = mul_cofactor(ai, m.u1, ca1);
        let (vb1, next_cb1) = mul_cofactor(bi, m.v1, cb1);
        let (ua2, next_ca2) = mul_cofactor(ai, m.u2, ca2);
        let (vb2, next_cb2) = mul_cofactor(bi, m.v2, cb2);
        ca1 = next_ca1;
        cb1 = next_cb1;
        ca2 = next_ca2;
        cb2 = next_cb2;
        if even {
          (a[i], ba) = sub_with_borrow(ua1, vb1, ba);
          (b[i], bb) = sub_with_borrow(vb2, ua2, bb);
        } else {
          (a[i], ba) = sub_with_borrow(vb1, ua1, ba);
          (b[i], bb) = sub_with_borrow(ua2, vb2, bb);
        }
        i += 1;
      }
      debug_assert!(
        if even {
          ca1 == cb1 + ba as u64 && cb2 == ca2 + bb as u64
        } else {
          cb1 == ca1 + ba as u64 && ca2 == cb2 + bb as u64
        },
        "Lehmer matrix combination borrowed"
      );
    }

    /// Divides `value` in place by a nonzero single limb `divisor`, leaving the quotient in
    /// `value` and returning the remainder.
    const fn div_rem_limb_in_place(value: &mut [Limb], divisor: Limb) -> Limb {
      debug_assert!(divisor != 0, "attempt to divide by zero");
      let len = value.len();
      if len < RECIPROCAL_LIMBS {
        let mut remainder: Limb = 0;
        let mut i = len;
        if i > 0 {
          i -= 1;
          let top = value[i];
          value[i] = top / divisor;
          remainder = top % divisor;
        }
        while i > 0 {
          i -= 1;
          (value[i], remainder) = $div_rem_wide(remainder, value[i], divisor);
        }
        return remainder;
      }
      let shift = divisor.leading_zeros();
      let d = divisor << shift;
      let v = $reciprocal(d);
      let mut remainder = if shift == 0 {
        0
      } else {
        value[len - 1] >> (Limb::BITS - shift)
      };
      let mut i = len;
      while i > 0 {
        i -= 1;
        let mut limb = value[i] << shift;
        if shift > 0 && i > 0 {
          limb |= value[i - 1] >> (Limb::BITS - shift);
        }
        if remainder == 0 {
          let once = limb >= d;
          value[i] = once as Limb;
          remainder = if once { limb - d } else { limb };
        } else {
          (value[i], remainder) = div_2by1(remainder, limb, d, v);
        }
      }
      remainder >> shift
    }

    /// Replaces `(a[..an], b[..bn])` (`A >= B > 0`) with `(B, A % B)` in place, returning the new
    /// `(an, bn)`. Requires `a.len() >= an + 1` and `b.len() >= bn`.
    const fn rem_step_in_place(
      a: &mut [Limb],
      an: usize,
      b: &mut [Limb],
      bn: usize,
      scratch: &mut [Limb],
      t: Thresholds,
    ) -> (usize, usize) {
      debug_assert!(an >= bn && bn >= 1, "invalid division step lengths");
      if bn == 1 {
        let d = b[0];
        let rem = div_rem_limb_in_place(a.split_at_mut(an).0, d);
        a[0] = d;
        b[0] = rem;
        return (1, (rem != 0) as usize);
      }
      if an == bn {
        let (az, bz) = (a[an - 1].leading_zeros(), b[bn - 1].leading_zeros());
        if bz < az + Limb::BITS / 2 {
          if az == bz {
            let borrow = sub_assign(a.split_at_mut(bn).0, b.split_at(bn).0);
            debug_assert!(!borrow, "same-bit-length remainder borrowed");
          } else {
            let mut est = top_bits(a[an - 1], a[an - 2], az) / top_bits(b[bn - 1], b[bn - 2], az);
            if submul_limb(a.split_at_mut(bn).0, 0, b, bn, est) != 0 {
              est -= 1;
              let _ = est;
              let carry = add_back(a.split_at_mut(bn).0, 0, b.split_at(bn).0);
              debug_assert!(carry, "the add-back cancels the borrow");
            }
          }
          let mut i = 0;
          while i < bn {
            (a[i], b[i]) = (b[i], a[i]);
            i += 1;
          }
          return (bn, slice_significant(b.split_at(bn).0));
        }
      }
      let shift = b[bn - 1].leading_zeros();
      let (dp, rest) = scratch.split_at_mut(bn);
      let lost = shift_left_into(dp, b, bn, shift);
      debug_assert!(lost == 0, "normalization dropped divisor bits");
      let top = if shift == 0 {
        0
      } else {
        shl_assign(a.split_at_mut(an).0, shift)
      };
      a[an] = top;
      let nn = if top != 0 { an + 1 } else { an };
      let v = reciprocal_pair(dp[bn - 1], dp[bn - 2]);
      if bn >= t.division_halves && an >= bn + t.division_halves {
        let qn = nn - bn;
        let (qp, div_scratch) = rest.split_at_mut(qn);
        let _ = divide_by_halves(qp, a.split_at_mut(nn).0, dp, v, div_scratch, t);
      } else {
        let _ = divide_schoolbook(a.split_at_mut(nn).0, dp, v);
      }
      let mut i = 0;
      while i < bn {
        let mut rem_limb = a[i] >> shift;
        if shift > 0 && i + 1 < bn {
          rem_limb |= a[i + 1] << (Limb::BITS - shift);
        }
        a[i] = b[i];
        b[i] = rem_limb;
        i += 1;
      }
      (bn, slice_significant(b.split_at(bn).0))
    }

    /// Unit-determinant `2x2` cofactor matrix `[[m00, m01], [m10, m11]]`
    /// (`m00 * m11 - m01 * m10 == 1`) backed by four equal-length mutable working slices, with `n`
    /// (`1 <= n <= cap`) bounding the significant limb count of all four entries and every limb
    /// from `n` to `cap` kept zero.
    struct Matrix<'a> {
      m00: &'a mut [Limb],
      m01: &'a mut [Limb],
      m10: &'a mut [Limb],
      m11: &'a mut [Limb],
      n: usize,
    }

    /// Capacity per matrix entry for a half-GCD call on `n`-limb slices.
    #[inline]
    const fn hgcd_matrix_cap(n: usize) -> usize {
      n.div_ceil(2).saturating_add(1)
    }

    /// Total working limbs (`4 * cap`) occupied by a `Matrix` for `n`-limb slices.
    #[inline]
    const fn hgcd_matrix_limbs(n: usize) -> usize {
      hgcd_matrix_cap(n).saturating_mul(4)
    }

    /// Splits `4 * hgcd_matrix_cap(m_len)` limbs from `work`, initializes them to the `2x2`
    /// identity matrix `[[1, 0], [0, 1]]` with `n = 1`, and returns `(matrix, remaining_work)`.
    const fn init_hgcd_matrix(work: &mut [Limb], m_len: usize) -> (Matrix<'_>, &mut [Limb]) {
      let cap = hgcd_matrix_cap(m_len);
      let (mat_buf, rest) = work.split_at_mut(cap * 4);
      let (m00, after00) = mat_buf.split_at_mut(cap);
      let (m01, after01) = after00.split_at_mut(cap);
      let (m10, m11) = after01.split_at_mut(cap);
      m00[0] = 1;
      m01[0] = 0;
      m10[0] = 0;
      m11[0] = 1;
      let mut i = 1;
      while i < cap {
        m00[i] = 0;
        m01[i] = 0;
        m10[i] = 0;
        m11[i] = 0;
        i += 1;
      }
      (
        Matrix {
          m00,
          m01,
          m10,
          m11,
          n: 1,
        },
        rest,
      )
    }

    /// Right-multiplies one matrix row `(row0, row1)` of significant bound `mn` in place by the
    /// `u64` cofactor matrix `[[s00, s01], [s10, s11]]`, draining multi-limb `u64` carries across
    /// narrow limb types and returning the updated significant bound.
    const fn matrix_mul_scalar_row(
      row0: &mut [Limb],
      row1: &mut [Limb],
      mn: usize,
      s: (u64, u64, u64, u64),
    ) -> usize {
      let (s00, s01, s10, s11) = s;
      let (mut c0, mut d0, mut c1, mut d1): (u64, u64, u64, u64) = (0, 0, 0, 0);
      let (mut carry0, mut carry1) = (false, false);
      let mut i = 0;
      while i < mn || c0 != 0 || d0 != 0 || carry0 || c1 != 0 || d1 != 0 || carry1 {
        let x0 = if i < mn { row0[i] } else { 0 };
        let x1 = if i < mn { row1[i] } else { 0 };
        let (p0, next_c0) = mul_cofactor(x0, s00, c0);
        let (q0, next_d0) = mul_cofactor(x1, s10, d0);
        let (p1, next_c1) = mul_cofactor(x0, s01, c1);
        let (q1, next_d1) = mul_cofactor(x1, s11, d1);
        c0 = next_c0;
        d0 = next_d0;
        c1 = next_c1;
        d1 = next_d1;
        let (part0, f0) = p0.overflowing_add(q0);
        let (sum0, g0) = part0.overflowing_add(carry0 as Limb);
        row0[i] = sum0;
        carry0 = f0 || g0;
        let (part1, f1) = p1.overflowing_add(q1);
        let (sum1, g1) = part1.overflowing_add(carry1 as Limb);
        row1[i] = sum1;
        carry1 = f1 || g1;
        i += 1;
      }
      i
    }

    impl Matrix<'_> {
      /// Right-multiplies `self` in place by the `u64` matrix `[[s00, s01], [s10, s11]]` and trims
      /// `self.n` down to at least `1`.
      const fn mul_scalar(&mut self, s00: u64, s01: u64, s10: u64, s11: u64) {
        let mn = self.n;
        let s = (s00, s01, s10, s11);
        let r0 = matrix_mul_scalar_row(self.m00, self.m01, mn, s);
        let r1 = matrix_mul_scalar_row(self.m10, self.m11, mn, s);
        let mut new_n = larger(mn, larger(r0, r1));
        while new_n > 1
          && self.m00[new_n - 1] == 0
          && self.m01[new_n - 1] == 0
          && self.m10[new_n - 1] == 0
          && self.m11[new_n - 1] == 0
        {
          new_n -= 1;
        }
        self.n = new_n;
      }
    }

    /// Simulates half-GCD quotient steps on the 128-bit prefixes `a1 >= a2` with threshold
    /// `margin` (`>= 1`), stopping before any remainder could drop below the `s`-limb boundary.
    const fn simulate_hgcd(mut a1: u128, mut a2: u128, margin: u128) -> Cofactors {
      let (mut u1, mut u2): (u64, u64) = (1, 0);
      let (mut v1, mut v2): (u64, u64) = (0, 1);
      let mut steps: u32 = 0;
      while a2 != 0 {
        let (q, r) = if a1 < a2 {
          (0, a1)
        } else {
          let d1 = a1 - a2;
          if d1 < a2 {
            (1, d1)
          } else {
            let d2 = d1 - a2;
            if d2 < a2 {
              (2, d2)
            } else {
              let d3 = d2 - a2;
              if d3 < a2 {
                (3, d3)
              } else {
                (a1 / a2, a1 % a2)
              }
            }
          }
        };
        if q > u64::MAX as u128 {
          break;
        }
        let nu = u1 as u128 + q * u2 as u128;
        let nv = v1 as u128 + q * v2 as u128;
        if nu > u64::MAX as u128 || nv > u64::MAX as u128 {
          break;
        }
        if r < nv || r - nv < margin || a2 - r < v2 as u128 + nv {
          break;
        }
        a1 = a2;
        a2 = r;
        u1 = u2;
        u2 = nu as u64;
        v1 = v2;
        v2 = nv as u64;
        steps += 1;
      }
      Cofactors {
        u1,
        v1,
        u2,
        v2,
        steps,
      }
    }

    /// Applies positive-determinant slot-preserving half-GCD cofactors `(fa0, fb0, fa1, fb1)` in
    /// place to `ap` and `bp` of equal length:
    /// `(ap, bp) <- (fa0 * ap - fb0 * bp, fb1 * bp - fa1 * ap)`.
    const fn apply_hgcd_cofactors(
      ap: &mut [Limb],
      bp: &mut [Limb],
      factors: (u64, u64, u64, u64),
    ) {
      debug_assert!(ap.len() == bp.len(), "hgcd cofactor slices differ in length");
      let (fa0, fb0, fa1, fb1) = factors;
      let (mut ca0, mut cb0, mut ca1, mut cb1): (u64, u64, u64, u64) = (0, 0, 0, 0);
      let (mut ba, mut bb) = (false, false);
      let mut i = 0;
      while i < ap.len() {
        let (ai, bi) = (ap[i], bp[i]);
        let (pa0, next_ca0) = mul_cofactor(ai, fa0, ca0);
        let (pb0, next_cb0) = mul_cofactor(bi, fb0, cb0);
        let (pa1, next_ca1) = mul_cofactor(ai, fa1, ca1);
        let (pb1, next_cb1) = mul_cofactor(bi, fb1, cb1);
        ca0 = next_ca0;
        cb0 = next_cb0;
        ca1 = next_ca1;
        cb1 = next_cb1;
        (ap[i], ba) = sub_with_borrow(pa0, pb0, ba);
        (bp[i], bb) = sub_with_borrow(pb1, pa1, bb);
        i += 1;
      }
      debug_assert!(
        ca0 == cb0 + ba as u64 && cb1 == ca1 + bb as u64,
        "half-GCD cofactor combination borrowed"
      );
    }

    /// Adds `src[..mn] * q_slice` into `dst` (whose limbs above `mn` are zero) using `work` for the
    /// product and multiplication scratch, returning the new significant limb count of `dst`.
    const fn hgcd_subdiv_col_add(
      dst: &mut [Limb],
      src: &[Limb],
      mn: usize,
      q_slice: &[Limb],
      work: &mut [Limb],
      t: Thresholds,
    ) -> usize {
      let src_len = slice_significant(src.split_at(mn).0);
      if src_len == 0 {
        return slice_significant(dst.split_at(mn).0);
      }
      let plen = src_len + q_slice.len();
      let (prod, mul_ws) = work.split_at_mut(plen);
      multiply(prod, src.split_at(src_len).0, q_slice, mul_ws, t);
      let plen_sig = slice_significant(prod);
      let top = larger(mn, plen_sig);
      let carry = add_assign(dst.split_at_mut(top).0, prod.split_at(plen_sig).0);
      if carry {
        dst[top] = 1;
        top + 1
      } else {
        slice_significant(dst.split_at(top).0)
      }
    }

    /// Backed-off multi-limb division step for half-GCD when 128-bit simulation takes zero steps:
    /// divides the larger of `(ap, bp)` by the smaller inside `work` (backing off by one quotient
    /// unit when the remainder would have at most `s` limbs, and returning `0` without modifying
    /// `ap`, `bp`, or `mat` when `ap == bp` or the backed-off quotient is zero).
    const fn hgcd_subdiv_step(
      ap: &mut [Limb],
      bp: &mut [Limb],
      s: usize,
      mat: &mut Matrix<'_>,
      work: &mut [Limb],
      t: Thresholds,
    ) -> usize {
      let an = slice_significant(ap);
      let bn = slice_significant(bp);
      let (big, ln, small, sn, reduce_first) =
        match cmp_slices(ap.split_at(an).0, bp.split_at(bn).0) {
          Ordering::Equal => return 0,
          Ordering::Greater => (ap, an, bp, bn, true),
          Ordering::Less => (bp, bn, ap, an, false),
        };
      debug_assert!(sn > s && sn >= 2, "invalid half-GCD division step divisor");
      let qn_max = ln - sn + 1;
      let (qp, after_qp) = work.split_at_mut(qn_max);
      let mut qn;
      let mut rn;
      {
        let (np, after_np) = after_qp.split_at_mut(ln + 1);
        let (dp, div_scratch) = after_np.split_at_mut(sn);
        let shift = small[sn - 1].leading_zeros();
        let lost = shift_left_into(dp, small, sn, shift);
        debug_assert!(lost == 0, "normalization dropped divisor bits");
        let top = shift_left_into(np, big, ln, shift);
        np[ln] = top;
        let nn_div = if top != 0 { ln + 1 } else { ln };
        let q_low = nn_div - sn;
        let v = reciprocal_pair(dp[sn - 1], dp[sn - 2]);
        let high = if sn >= t.division_halves && ln >= sn + t.division_halves {
          divide_by_halves(
            qp.split_at_mut(q_low).0,
            np.split_at_mut(nn_div).0,
            dp,
            v,
            div_scratch,
            t,
          )
        } else {
          let h = divide_schoolbook(np.split_at_mut(nn_div).0, dp, v);
          let mut j = 0;
          while j < q_low {
            qp[j] = np[sn + j];
            j += 1;
          }
          h
        };
        if q_low < qn_max {
          qp[q_low] = high;
        } else {
          debug_assert!(high == 0, "shifted dividend produced extra quotient limb");
        }
        let mut i = 0;
        while i < sn {
          let mut rem_limb = np[i] >> shift;
          if shift > 0 && i + 1 < sn {
            rem_limb |= np[i + 1] << (Limb::BITS - shift);
          }
          np[i] = rem_limb;
          i += 1;
        }
        qn = slice_significant(qp);
        rn = slice_significant(np.split_at(sn).0);
        if rn <= s {
          if qn == 1 && qp[0] == 1 {
            return 0;
          }
          let borrow = decrement(qp.split_at_mut(qn).0);
          debug_assert!(!borrow, "quotient above one borrowed on decrement");
          qn = slice_significant(qp.split_at(qn).0);
          let mut k = 0;
          while k < sn {
            big[k] = np[k];
            k += 1;
          }
          while k < ln {
            big[k] = 0;
            k += 1;
          }
          let carry = add_assign(big.split_at_mut(sn).0, small.split_at(sn).0);
          if carry {
            debug_assert!(sn < ln, "backed-off remainder overflowed dividend length");
            big[sn] = 1;
          }
          rn = slice_significant(big.split_at(ln).0);
        } else {
          let mut k = 0;
          while k < sn {
            big[k] = np[k];
            k += 1;
          }
          while k < ln {
            big[k] = 0;
            k += 1;
          }
        }
      }
      let q_slice = qp.split_at(qn).0;
      let mn = mat.n;
      let (n0, n1) = if reduce_first {
        let a_len = hgcd_subdiv_col_add(mat.m01, mat.m00, mn, q_slice, after_qp, t);
        let b_len = hgcd_subdiv_col_add(mat.m11, mat.m10, mn, q_slice, after_qp, t);
        (a_len, b_len)
      } else {
        let a_len = hgcd_subdiv_col_add(mat.m00, mat.m01, mn, q_slice, after_qp, t);
        let b_len = hgcd_subdiv_col_add(mat.m10, mat.m11, mn, q_slice, after_qp, t);
        (a_len, b_len)
      };
      mat.n = larger(1, larger(n0, n1));
      larger(rn, sn)
    }

    /// Single half-GCD reduction step on `(ap[..nn], bp[..nn])` stopping above `s` limbs: tries a
    /// 128-bit prefix simulation first and falls back to `hgcd_subdiv_step` on wide quotients,
    /// returning the new upper bound on significant limbs (`0` when no step leaves both `> s`).
    const fn hgcd_step(
      nn: usize,
      ap: &mut [Limb],
      bp: &mut [Limb],
      s: usize,
      mat: &mut Matrix<'_>,
      work: &mut [Limb],
      t: Thresholds,
    ) -> usize {
      let an = slice_significant(ap.split_at(nn).0);
      let bn = slice_significant(bp.split_at(nn).0);
      if an <= s || bn <= s {
        return 0;
      }
      let cur_n = larger(an, bn);
      let top_a = Limb::BITS * (an as u32 - 1) + (Limb::BITS - 1 - ap[an - 1].leading_zeros());
      let top_b = Limb::BITS * (bn as u32 - 1) + (Limb::BITS - 1 - bp[bn - 1].leading_zeros());
      let top = if top_a >= top_b { top_a } else { top_b };
      let k = if top < 128 { 0 } else { top - 127 };
      let w_a = window(ap.split_at(an).0, k);
      let w_b = window(bp.split_at(bn).0, k);
      let bs = (Limb::BITS as u64) * (s as u64);
      let margin = if bs <= k as u64 {
        1u128
      } else {
        1u128 << (bs - k as u64) as u32
      };
      let swapped = matches!(cmp_slices(ap.split_at(an).0, bp.split_at(bn).0), Ordering::Less);
      let (a1, a2) = if swapped { (w_b, w_a) } else { (w_a, w_b) };
      let c = simulate_hgcd(a1, a2, margin);
      if c.steps > 0 {
        let mut i = an;
        while i < cur_n {
          ap[i] = 0;
          i += 1;
        }
        let mut j = bn;
        while j < cur_n {
          bp[j] = 0;
          j += 1;
        }
        let even = c.steps & 1 == 0;
        let factors = match (swapped, even) {
          (false, true) => (c.u1, c.v1, c.u2, c.v2),
          (false, false) => (c.u2, c.v2, c.u1, c.v1),
          (true, true) => (c.v2, c.u2, c.v1, c.u1),
          (true, false) => (c.v1, c.u1, c.v2, c.u2),
        };
        apply_hgcd_cofactors(
          ap.split_at_mut(cur_n).0,
          bp.split_at_mut(cur_n).0,
          factors,
        );
        mat.mul_scalar(factors.3, factors.1, factors.2, factors.0);
        let new_an = slice_significant(ap.split_at(cur_n).0);
        let new_bn = slice_significant(bp.split_at(cur_n).0);
        debug_assert!(new_an > s && new_bn > s, "half-GCD simulation breached s");
        return larger(new_an, new_bn);
      }
      hgcd_subdiv_step(
        ap.split_at_mut(cur_n).0,
        bp.split_at_mut(cur_n).0,
        s,
        mat,
        work,
        t,
      )
    }

    /// Adds `low * m_entry` into `target[..cur_len]` (zeroing `target` between `cur_len` and the
    /// product length if the product is longer), returning `(new_cur_len, top_carry)`.
    const fn hgcd_add_low_prod(
      target: &mut [Limb],
      mut cur_len: usize,
      low: &[Limb],
      m_entry: &[Limb],
      prod_buf: &mut [Limb],
      mul_ws: &mut [Limb],
      t: Thresholds,
    ) -> (usize, Limb) {
      if low.is_empty() || m_entry.is_empty() {
        return (cur_len, 0);
      }
      let plen = low.len() + m_entry.len();
      let prod = prod_buf.split_at_mut(plen).0;
      multiply(prod, low, m_entry, mul_ws, t);
      if plen > cur_len {
        let mut i = cur_len;
        while i < plen {
          target[i] = 0;
          i += 1;
        }
        cur_len = plen;
      }
      let carry = add_assign(target.split_at_mut(cur_len).0, prod);
      (cur_len, carry as Limb)
    }

    /// Subtracts `low * m_entry` from `(target[..cur_len], top_carry)` and commits any remaining
    /// `top_carry` into `target[cur_len]`, returning the updated length bound.
    const fn hgcd_sub_low_prod(
      target: &mut [Limb],
      mut cur_len: usize,
      mut top_carry: Limb,
      low: &[Limb],
      m_entry: &[Limb],
      work: &mut [Limb],
      t: Thresholds,
    ) -> usize {
      if !low.is_empty() && !m_entry.is_empty() {
        let plen = low.len() + m_entry.len();
        let (prod, mul_ws) = work.split_at_mut(plen);
        multiply(prod, low, m_entry, mul_ws, t);
        if plen > cur_len {
          target[cur_len] = top_carry;
          top_carry = 0;
          let mut i = cur_len + 1;
          while i < plen {
            target[i] = 0;
            i += 1;
          }
          cur_len = plen;
        }
        let borrow = sub_assign(target.split_at_mut(cur_len).0, prod);
        debug_assert!(!borrow || top_carry > 0, "hgcd_adjust went negative");
        top_carry -= borrow as Limb;
      }
      if top_carry > 0 {
        target[cur_len] = top_carry;
        cur_len += 1;
      }
      cur_len
    }

    /// Applies `mat^-1 = [[m11, -m01], [-m10, m00]]` to the low `p` limbs of `(ap, bp)` and adds
    /// the already-reduced top parts `(ap[p..p + nn], bp[p..p + nn]) * 2^(B * p)` in place, using
    /// a single saved `p`-limb copy of `ap[..p]` and one `(p + mat.n)`-limb product buffer in
    /// `work`.
    const fn hgcd_adjust(
      mat: &Matrix<'_>,
      nn: usize,
      ap: &mut [Limb],
      bp: &mut [Limb],
      p: usize,
      work: &mut [Limb],
      t: Thresholds,
    ) -> usize {
      let total_len = ap.len();
      debug_assert!(
        p >= 1 && bp.len() == total_len && p + nn <= total_len,
        "invalid hgcd_adjust lengths"
      );
      let mn = mat.n;
      let prod_cap = p + mn;
      let (a_low_copy, after_copy) = work.split_at_mut(p);
      copy_limbs(a_low_copy, ap.split_at(p).0);
      let an_low = slice_significant(a_low_copy);
      let bn_low = slice_significant(bp.split_at(p).0);

      let mut i = 0;
      while i < p {
        ap[i] = 0;
        i += 1;
      }
      let m00_n = slice_significant(mat.m00.split_at(mn).0);
      let m01_n = slice_significant(mat.m01.split_at(mn).0);
      let m10_n = slice_significant(mat.m10.split_at(mn).0);
      let m11_n = slice_significant(mat.m11.split_at(mn).0);

      let (a_len1, top_a) = {
        let (prod_buf, mul_ws) = after_copy.split_at_mut(prod_cap);
        hgcd_add_low_prod(
          ap,
          p + nn,
          a_low_copy.split_at(an_low).0,
          mat.m11.split_at(m11_n).0,
          prod_buf,
          mul_ws,
          t,
        )
      };
      let a_cur_len = hgcd_sub_low_prod(
        ap,
        a_len1,
        top_a,
        bp.split_at(bn_low).0,
        mat.m01.split_at(m01_n).0,
        after_copy,
        t,
      );
      let mut k = a_cur_len;
      while k < total_len {
        ap[k] = 0;
        k += 1;
      }

      // Compute `m00 * b_low` into `after_copy` before clearing `bp[..p]`.
      let (mut b_cur_len, mut top_b) = (p + nn, 0);
      if bn_low > 0 && m00_n > 0 {
        let plen = bn_low + m00_n;
        let (prod, mul_ws) = after_copy.split_at_mut(plen);
        multiply(prod, bp.split_at(bn_low).0, mat.m00.split_at(m00_n).0, mul_ws, t);
        let mut j = 0;
        while j < p {
          bp[j] = 0;
          j += 1;
        }
        if plen > b_cur_len {
          let mut z = b_cur_len;
          while z < plen {
            bp[z] = 0;
            z += 1;
          }
          b_cur_len = plen;
        }
        top_b = add_assign(bp.split_at_mut(b_cur_len).0, prod) as Limb;
      } else {
        let mut j = 0;
        while j < p {
          bp[j] = 0;
          j += 1;
        }
      }
      b_cur_len = hgcd_sub_low_prod(
        bp,
        b_cur_len,
        top_b,
        a_low_copy.split_at(an_low).0,
        mat.m10.split_at(m10_n).0,
        after_copy,
        t,
      );
      let mut z = b_cur_len;
      while z < total_len {
        bp[z] = 0;
        z += 1;
      }

      let new_an = slice_significant(ap.split_at(a_cur_len).0);
      let new_bn = slice_significant(bp.split_at(b_cur_len).0);
      larger(new_an, new_bn)
    }

    /// Multiplies one row `(row0, row1)` of significant bound `rn` in place on the right by `m_mat`
    /// using four unsigned multiplications, zeroing limbs above the result up to `row0.len()` and
    /// returning the new significant bound of the row.
    const fn matrix_mul_row_8(
      row0: &mut [Limb],
      row1: &mut [Limb],
      rn: usize,
      m_mat: &Matrix<'_>,
      work: &mut [Limb],
      t: Thresholds,
    ) -> usize {
      let mn = m_mat.n;
      let cap = row0.len();
      let plen = rn + mn;
      let (t0, after_t0) = work.split_at_mut(rn);
      let (prod_buf, mul_ws) = after_t0.split_at_mut(plen);
      copy_limbs(t0, row0.split_at(rn).0);
      let r0_n = slice_significant(t0);
      let r1_n = slice_significant(row1.split_at(rn).0);
      let m00_n = slice_significant(m_mat.m00.split_at(mn).0);
      let m01_n = slice_significant(m_mat.m01.split_at(mn).0);
      let m10_n = slice_significant(m_mat.m10.split_at(mn).0);
      let m11_n = slice_significant(m_mat.m11.split_at(mn).0);

      let mut i = 0;
      while i < cap {
        row0[i] = 0;
        i += 1;
      }
      if r0_n > 0 && m00_n > 0 {
        let l0 = r0_n + m00_n;
        let prod = prod_buf.split_at_mut(l0).0;
        multiply(prod, t0.split_at(r0_n).0, m_mat.m00.split_at(m00_n).0, mul_ws, t);
        let sig = slice_significant(prod);
        copy_limbs(row0.split_at_mut(sig).0, prod.split_at(sig).0);
      }
      if r1_n > 0 && m10_n > 0 {
        let l1 = r1_n + m10_n;
        let prod = prod_buf.split_at_mut(l1).0;
        multiply(prod, row1.split_at(r1_n).0, m_mat.m10.split_at(m10_n).0, mul_ws, t);
        let sig = slice_significant(prod);
        let carry = add_assign(row0, prod.split_at(sig).0);
        debug_assert!(!carry, "matrix product row0 overflowed capacity");
      }

      if r1_n > 0 && m11_n > 0 {
        let l1 = r1_n + m11_n;
        let prod = prod_buf.split_at_mut(l1).0;
        multiply(prod, row1.split_at(r1_n).0, m_mat.m11.split_at(m11_n).0, mul_ws, t);
        let sig = slice_significant(prod);
        let mut j = 0;
        while j < cap {
          row1[j] = if j < sig { prod[j] } else { 0 };
          j += 1;
        }
      } else {
        let mut j = 0;
        while j < cap {
          row1[j] = 0;
          j += 1;
        }
      }
      if r0_n > 0 && m01_n > 0 {
        let l0 = r0_n + m01_n;
        let prod = prod_buf.split_at_mut(l0).0;
        multiply(prod, t0.split_at(r0_n).0, m_mat.m01.split_at(m01_n).0, mul_ws, t);
        let sig = slice_significant(prod);
        let carry = add_assign(row1, prod.split_at(sig).0);
        debug_assert!(!carry, "matrix product row1 overflowed capacity");
      }

      larger(slice_significant(row0), slice_significant(row1))
    }

    /// Sign-magnitude sum `(-1)^a_neg * a + (-1)^b_neg * b` into `out`, returning whether the
    /// result is negative (`false` for zero).
    const fn sm_add(
      a: &[Limb],
      a_neg: bool,
      b: &[Limb],
      b_neg: bool,
      out: &mut [Limb],
    ) -> bool {
      let an = slice_significant(a);
      let bn = slice_significant(b);
      if a_neg == b_neg {
        let mut carry = false;
        let mut i = 0;
        while i < out.len() {
          let ai = if i < an { a[i] } else { 0 };
          let bi = if i < bn { b[i] } else { 0 };
          let (part, f0) = ai.overflowing_add(bi);
          let (sum, f1) = part.overflowing_add(carry as Limb);
          out[i] = sum;
          carry = f0 || f1;
          i += 1;
        }
        debug_assert!(!carry, "sm_add overflowed output buffer");
        return if slice_significant(out) > 0 { a_neg } else { false };
      }
      let (big, big_n, small, small_n, neg) = match cmp_slices(a.split_at(an).0, b.split_at(bn).0) {
        Ordering::Equal => {
          let mut i = 0;
          while i < out.len() {
            out[i] = 0;
            i += 1;
          }
          return false;
        }
        Ordering::Greater => (a, an, b, bn, a_neg),
        Ordering::Less => (b, bn, a, an, b_neg),
      };
      let mut borrow = false;
      let mut i = 0;
      while i < out.len() {
        let bi = if i < big_n { big[i] } else { 0 };
        let si = if i < small_n { small[i] } else { 0 };
        (out[i], borrow) = sub_with_borrow(bi, si, borrow);
        i += 1;
      }
      debug_assert!(!borrow, "sm_add subtraction borrowed");
      neg
    }

    /// In-place sign-magnitude update `acc <- (-1)^acc_neg * acc + (-1)^rhs_neg * rhs`, returning
    /// whether the updated accumulator is negative (`false` for zero).
    const fn sm_add_assign(
      acc: &mut [Limb],
      acc_neg: bool,
      rhs: &[Limb],
      rhs_neg: bool,
    ) -> bool {
      let an = slice_significant(acc);
      let bn = slice_significant(rhs);
      if acc_neg == rhs_neg {
        let mut carry = false;
        let mut i = 0;
        while i < acc.len() {
          let ai = if i < an { acc[i] } else { 0 };
          let bi = if i < bn { rhs[i] } else { 0 };
          let (part, f0) = ai.overflowing_add(bi);
          let (sum, f1) = part.overflowing_add(carry as Limb);
          acc[i] = sum;
          carry = f0 || f1;
          i += 1;
        }
        debug_assert!(!carry, "sm_add_assign overflowed accumulator");
        return if slice_significant(acc) > 0 { acc_neg } else { false };
      }
      match cmp_slices(acc.split_at(an).0, rhs.split_at(bn).0) {
        Ordering::Equal => {
          let mut i = 0;
          while i < acc.len() {
            acc[i] = 0;
            i += 1;
          }
          false
        }
        Ordering::Greater => {
          let mut borrow = false;
          let mut i = 0;
          while i < acc.len() {
            let ai = if i < an { acc[i] } else { 0 };
            let bi = if i < bn { rhs[i] } else { 0 };
            (acc[i], borrow) = sub_with_borrow(ai, bi, borrow);
            i += 1;
          }
          debug_assert!(!borrow, "sm_add_assign borrowed");
          acc_neg
        }
        Ordering::Less => {
          let mut borrow = false;
          let mut i = 0;
          while i < acc.len() {
            let ai = if i < an { acc[i] } else { 0 };
            let bi = if i < bn { rhs[i] } else { 0 };
            (acc[i], borrow) = sub_with_borrow(bi, ai, borrow);
            i += 1;
          }
          debug_assert!(!borrow, "sm_add_assign reverse borrowed");
          rhs_neg
        }
      }
    }

    /// Sign-magnitude product `((-1)^a_neg * a) * ((-1)^b_neg * b)` into `out`, zero-extending
    /// above the product and returning whether the result is negative (`false` for zero).
    const fn sm_mul(
      a: &[Limb],
      a_neg: bool,
      b: &[Limb],
      b_neg: bool,
      out: &mut [Limb],
      mul_ws: &mut [Limb],
      t: Thresholds,
    ) -> bool {
      let an = slice_significant(a);
      let bn = slice_significant(b);
      if an == 0 || bn == 0 {
        let mut i = 0;
        while i < out.len() {
          out[i] = 0;
          i += 1;
        }
        return false;
      }
      let plen = an + bn;
      multiply(
        out.split_at_mut(plen).0,
        a.split_at(an).0,
        b.split_at(bn).0,
        mul_ws,
        t,
      );
      let mut i = plen;
      while i < out.len() {
        out[i] = 0;
        i += 1;
      }
      if slice_significant(out) > 0 {
        a_neg != b_neg
      } else {
        false
      }
    }

    /// Multiplies `r_mat <- r_mat * m_mat` in place using Winograd's seven-product Strassen
    /// schedule over sign-magnitude buffers in `work`.
    const fn matrix_mul_strassen(
      r_mat: &mut Matrix<'_>,
      m_mat: &Matrix<'_>,
      work: &mut [Limb],
      t: Thresholds,
    ) {
      let (rn, mn, cap) = (r_mat.n, m_mat.n, r_mat.m00.len());
      let slen = rn + 1;
      let tlen = mn + 1;
      let plen = rn + mn + 2;

      let (s0, rest) = work.split_at_mut(slen);
      let (s1, rest) = rest.split_at_mut(slen);
      let (s2, rest) = rest.split_at_mut(slen);
      let (s3, rest) = rest.split_at_mut(slen);
      let (t0, rest) = rest.split_at_mut(tlen);
      let (t1, rest) = rest.split_at_mut(tlen);
      let (acc1, rest) = rest.split_at_mut(plen);
      let (acc2, rest) = rest.split_at_mut(plen);
      let (acc3, mul_ws) = rest.split_at_mut(plen);

      let s0_neg = sm_add(
        r_mat.m10.split_at(rn).0,
        false,
        r_mat.m11.split_at(rn).0,
        false,
        s0,
      );
      let s1_neg = sm_add(s0, s0_neg, r_mat.m00.split_at(rn).0, true, s1);
      let s2_neg = sm_add(
        r_mat.m00.split_at(rn).0,
        false,
        r_mat.m10.split_at(rn).0,
        true,
        s2,
      );
      let s3_neg = sm_add(r_mat.m01.split_at(rn).0, false, s1, !s1_neg, s3);

      let p0_neg = sm_mul(
        r_mat.m00.split_at(rn).0,
        false,
        m_mat.m00.split_at(mn).0,
        false,
        acc1,
        mul_ws,
        t,
      );
      let p1_neg = sm_mul(
        r_mat.m01.split_at(rn).0,
        false,
        m_mat.m10.split_at(mn).0,
        false,
        acc2,
        mul_ws,
        t,
      );

      let c00_neg = sm_add(acc1, p0_neg, acc2, p1_neg, acc3);
      debug_assert!(!c00_neg, "Strassen C00 went negative");
      let c00_len = slice_significant(acc3);
      let mut i = 0;
      while i < cap {
        r_mat.m00[i] = if i < c00_len { acc3[i] } else { 0 };
        i += 1;
      }

      let t0_neg = sm_add(
        m_mat.m01.split_at(mn).0,
        false,
        m_mat.m00.split_at(mn).0,
        true,
        t0,
      );
      let t1_neg = sm_add(m_mat.m11.split_at(mn).0, false, t0, !t0_neg, t1);

      let p3_neg = sm_mul(s1, s1_neg, t1, t1_neg, acc2, mul_ws, t);
      let u2_neg = sm_add_assign(acc1, p0_neg, acc2, p3_neg);

      let p2_neg = sm_mul(s0, s0_neg, t0, t0_neg, acc2, mul_ws, t);
      copy_limbs(s0.split_at_mut(rn).0, r_mat.m11.split_at(rn).0);
      s0[rn] = 0;

      let t2_neg = sm_add(
        m_mat.m11.split_at(mn).0,
        false,
        m_mat.m01.split_at(mn).0,
        true,
        t0,
      );
      let p4_neg = sm_mul(s2, s2_neg, t0, t2_neg, acc3, mul_ws, t);
      let u3_neg = sm_add_assign(acc3, p4_neg, acc1, u2_neg);

      let u2_p2_neg = sm_add_assign(acc1, u2_neg, acc2, p2_neg);
      let c11_neg = sm_add_assign(acc2, p2_neg, acc3, u3_neg);
      debug_assert!(!c11_neg, "Strassen C11 went negative");
      let c11_len = slice_significant(acc2);
      let mut j = 0;
      while j < cap {
        r_mat.m11[j] = if j < c11_len { acc2[j] } else { 0 };
        j += 1;
      }

      let t3_neg = sm_add(t1, t1_neg, m_mat.m10.split_at(mn).0, true, t0);
      let p6_neg = sm_mul(s0.split_at(rn).0, false, t0, t3_neg, acc2, mul_ws, t);
      let c10_neg = sm_add_assign(acc3, u3_neg, acc2, !p6_neg);
      debug_assert!(!c10_neg, "Strassen C10 went negative");
      let c10_len = slice_significant(acc3);
      let mut k = 0;
      while k < cap {
        r_mat.m10[k] = if k < c10_len { acc3[k] } else { 0 };
        k += 1;
      }

      let p5_neg = sm_mul(s3, s3_neg, m_mat.m11.split_at(mn).0, false, acc2, mul_ws, t);
      let c01_neg = sm_add_assign(acc1, u2_p2_neg, acc2, p5_neg);
      debug_assert!(!c01_neg, "Strassen C01 went negative");
      let c01_len = slice_significant(acc1);
      let mut z = 0;
      while z < cap {
        r_mat.m01[z] = if z < c01_len { acc1[z] } else { 0 };
        z += 1;
      }

      r_mat.n = larger(1, larger(larger(c00_len, c01_len), larger(c10_len, c11_len)));
      debug_assert!(r_mat.n <= cap, "Strassen matrix product overflowed capacity");
    }

    /// Multiplies `r_mat <- r_mat * m_mat` in place using `work`, switching from eight unsigned
    /// multiplications to Strassen's seven-product schedule when both matrix bounds reach
    /// `t.matrix_strassen`.
    const fn matrix_mul(
      r_mat: &mut Matrix<'_>,
      m_mat: &Matrix<'_>,
      work: &mut [Limb],
      t: Thresholds,
    ) {
      if r_mat.n >= t.matrix_strassen && m_mat.n >= t.matrix_strassen {
        matrix_mul_strassen(r_mat, m_mat, work, t);
        return;
      }
      let rn = r_mat.n;
      let n0 = matrix_mul_row_8(r_mat.m00, r_mat.m01, rn, m_mat, work, t);
      let n1 = matrix_mul_row_8(r_mat.m10, r_mat.m11, rn, m_mat, work, t);
      r_mat.n = larger(1, larger(n0, n1));
    }

    /// Subquadratic half-GCD on equal-length slices `(ap, bp)` of length `n`: reduces `(ap, bp)` in
    /// place until the next quotient step would drop a remainder to `<= s = n / 2 + 1` limbs,
    /// accumulating the unit-determinant transformation `(a_orig; b_orig) = mat * (a'; b')` into
    /// `mat` (initialized to the identity by the caller) and returning the new limb bound `nn > s`
    /// (`0` when no reduction step is possible).
    const fn hgcd(
      ap: &mut [Limb],
      bp: &mut [Limb],
      mat: &mut Matrix<'_>,
      work: &mut [Limb],
      t: Thresholds,
    ) -> usize {
      let n = ap.len();
      debug_assert!(bp.len() == n, "hgcd operand slices differ in length");
      let s = n / 2 + 1;
      if n <= s {
        return 0;
      }
      let an = slice_significant(ap);
      let bn = slice_significant(bp);
      if an <= s || bn <= s {
        return 0;
      }

      let mut nn = larger(an, bn);
      let mut success = false;
      if n < t.hgcd {
        loop {
          let step_nn = hgcd_step(nn, ap, bp, s, mat, work, t);
          if step_nn == 0 {
            return if success { nn } else { 0 };
          }
          nn = step_nn;
          success = true;
        }
      }

      let n2 = (3 * n) / 4 + 1;
      let p1 = n / 2;
      let nn_sub = hgcd(
        ap.split_at_mut(p1).1,
        bp.split_at_mut(p1).1,
        mat,
        work,
        t,
      );
      if nn_sub > 0 {
        nn = hgcd_adjust(mat, nn_sub, ap, bp, p1, work, t);
        success = true;
      }

      while nn > n2 {
        let step_nn = hgcd_step(nn, ap, bp, s, mat, work, t);
        if step_nn == 0 {
          return if success { nn } else { 0 };
        }
        nn = step_nn;
        success = true;
      }

      if nn > s + 2 {
        let p2 = 2 * s - nn + 1;
        let m2 = nn - p2;
        let (mut mat1, sub_work) = init_hgcd_matrix(work, m2);
        let nn_sub2 = hgcd(
          part_mut(ap, p2, m2),
          part_mut(bp, p2, m2),
          &mut mat1,
          sub_work,
          t,
        );
        if nn_sub2 > 0 {
          nn = hgcd_adjust(
            &mat1,
            nn_sub2,
            ap.split_at_mut(nn).0,
            bp.split_at_mut(nn).0,
            p2,
            sub_work,
            t,
          );
          matrix_mul(mat, &mat1, sub_work, t);
          success = true;
        }
      }

      loop {
        let step_nn = hgcd_step(nn, ap, bp, s, mat, work, t);
        if step_nn == 0 {
          return if success { nn } else { 0 };
        }
        nn = step_nn;
        success = true;
      }
    }

    /// Returns `true` when `m00 + m10 > m01 + m11` for a non-identity unit-determinant matrix
    /// `mat`, deciding which slot was reduced last when a half-GCD step ends in `a' == b'`, with
    /// zero scratch allocation.
    const fn matrix_col0_gt_col1(mat: &Matrix<'_>) -> bool {
      let mn = mat.n;
      let (mut c0, mut c1) = (false, false);
      let mut ord_low = Ordering::Equal;
      let mut i = 0;
      while i < mn {
        let (p0, f0) = mat.m00[i].overflowing_add(mat.m10[i]);
        let (sum0, g0) = p0.overflowing_add(c0 as Limb);
        c0 = f0 || g0;
        let (p1, f1) = mat.m01[i].overflowing_add(mat.m11[i]);
        let (sum1, g1) = p1.overflowing_add(c1 as Limb);
        c1 = f1 || g1;
        if sum0 < sum1 {
          ord_low = Ordering::Less;
        } else if sum0 > sum1 {
          ord_low = Ordering::Greater;
        }
        i += 1;
      }
      if c0 != c1 {
        c0
      } else {
        matches!(ord_low, Ordering::Greater)
      }
    }

    /// Updates the unsigned cosequence pair `(s0, s1)` of equal capacity in place by the half-GCD
    /// matrix `mat`: `(s0, s1) <- (m11 * s0 + m01 * s1, m10 * s0 + m00 * s1)`.
    const fn apply_matrix_cosequence(
      s0: &mut [Limb],
      s1: &mut [Limb],
      mat: &Matrix<'_>,
      work: &mut [Limb],
      t: Thresholds,
    ) {
      let cap = s0.len();
      debug_assert!(s1.len() == cap, "cosequence lengths differ");
      let mn = mat.n;
      let s0_n = slice_significant(s0);
      let s1_n = slice_significant(s1);
      let (s0_copy, after_copy) = work.split_at_mut(s0_n);
      copy_limbs(s0_copy, s0.split_at(s0_n).0);
      let (prod_buf, mul_ws) = after_copy.split_at_mut(cap + 1);

      let m00_n = slice_significant(mat.m00.split_at(mn).0);
      let m01_n = slice_significant(mat.m01.split_at(mn).0);
      let m10_n = slice_significant(mat.m10.split_at(mn).0);
      let m11_n = slice_significant(mat.m11.split_at(mn).0);

      let mut i = 0;
      while i < cap {
        s0[i] = 0;
        i += 1;
      }
      if m11_n > 0 && s0_n > 0 {
        let plen = m11_n + s0_n;
        debug_assert!(plen <= cap + 1, "cosequence product exceeds cap + 1");
        let prod = prod_buf.split_at_mut(plen).0;
        multiply(prod, mat.m11.split_at(m11_n).0, s0_copy, mul_ws, t);
        if plen == cap + 1 {
          debug_assert!(prod[cap] == 0, "cosequence product overflowed cap");
        }
        let copy_len = smaller(plen, cap);
        copy_limbs(s0.split_at_mut(copy_len).0, prod.split_at(copy_len).0);
      }
      if m01_n > 0 && s1_n > 0 {
        let plen = m01_n + s1_n;
        debug_assert!(plen <= cap + 1, "cosequence product exceeds cap + 1");
        let prod = prod_buf.split_at_mut(plen).0;
        multiply(prod, mat.m01.split_at(m01_n).0, s1.split_at(s1_n).0, mul_ws, t);
        if plen == cap + 1 {
          debug_assert!(prod[cap] == 0, "cosequence product overflowed cap");
        }
        let add_len = smaller(plen, cap);
        let carry = add_assign(s0, prod.split_at(add_len).0);
        debug_assert!(!carry, "cosequence addition overflowed cap");
      }

      if m00_n > 0 && s1_n > 0 {
        let plen = m00_n + s1_n;
        debug_assert!(plen <= cap + 1, "cosequence product exceeds cap + 1");
        let prod = prod_buf.split_at_mut(plen).0;
        multiply(prod, mat.m00.split_at(m00_n).0, s1.split_at(s1_n).0, mul_ws, t);
        if plen == cap + 1 {
          debug_assert!(prod[cap] == 0, "cosequence product overflowed cap");
        }
        let copy_len = smaller(plen, cap);
        let mut j = 0;
        while j < cap {
          s1[j] = if j < copy_len { prod[j] } else { 0 };
          j += 1;
        }
      } else {
        let mut j = 0;
        while j < cap {
          s1[j] = 0;
          j += 1;
        }
      }
      if m10_n > 0 && s0_n > 0 {
        let plen = m10_n + s0_n;
        debug_assert!(plen <= cap + 1, "cosequence product exceeds cap + 1");
        let prod = prod_buf.split_at_mut(plen).0;
        multiply(prod, mat.m10.split_at(m10_n).0, s0_copy, mul_ws, t);
        if plen == cap + 1 {
          debug_assert!(prod[cap] == 0, "cosequence product overflowed cap");
        }
        let add_len = smaller(plen, cap);
        let carry = add_assign(s1, prod.split_at(add_len).0);
        debug_assert!(!carry, "cosequence addition overflowed cap");
      }
    }

    /// Monotone upper bound on the working space of `hgcd_subdiv_step` across all lengths `<= n`
    /// with stopping threshold `s = n / 2 + 1`.
    const fn hgcd_subdiv_need_upto(n: usize, s: usize, t: Thresholds) -> usize {
      if n <= s {
        return 0;
      }
      let cap = hgcd_matrix_cap(n);
      let max_qn = n - s;
      let mut div_phase = n.saturating_mul(2).saturating_add(2);
      if n >= s.saturating_add(1).saturating_add(t.division_halves) {
        let max_sn = n - t.division_halves;
        let div_extra = larger(
          divide_halves_need_upto(max_qn, t),
          max_sn.saturating_add(multiply_need_upto(max_qn, max_sn - t.division_halves, t)),
        );
        div_phase = div_phase.saturating_add(div_extra);
      }
      let mul_phase = max_qn
        .saturating_add(cap.saturating_add(max_qn))
        .saturating_add(multiply_need_upto(cap, max_qn, t));
      larger(div_phase, mul_phase)
    }

    /// Monotone upper bound on the working space of `hgcd_adjust` for low length `<= p` and top
    /// half-GCD length `<= m_top`.
    const fn hgcd_adjust_need_upto(p: usize, m_top: usize, t: Thresholds) -> usize {
      let cap = hgcd_matrix_cap(m_top);
      p.saturating_add(p.saturating_add(cap))
        .saturating_add(multiply_need_upto(p, cap, t))
    }

    /// Monotone upper bound on the working space of `matrix_mul` for matrices with entry capacities
    /// `<= rn_cap` and `<= mn_cap`, covering both the eight-product and Strassen schedules.
    const fn matrix_mul_need_upto(rn_cap: usize, mn_cap: usize, t: Thresholds) -> usize {
      let base = rn_cap
        .saturating_mul(3)
        .saturating_add(mn_cap.saturating_mul(2))
        .saturating_add(multiply_need_upto(rn_cap, mn_cap, t));
      if rn_cap >= t.matrix_strassen && mn_cap >= t.matrix_strassen {
        let strassen = rn_cap
          .saturating_mul(7)
          .saturating_add(mn_cap.saturating_mul(5))
          .saturating_add(12)
          .saturating_add(multiply_need_upto(
            rn_cap.saturating_add(1),
            mn_cap.saturating_add(1),
            t,
          ));
        larger(base, strassen)
      } else {
        base
      }
    }

    /// Iterative `O(log n)` monotone upper bound on the working space of `hgcd` for any input slice
    /// length `<= n`: since the second recursive call's maximum length `2 * n2 - 2 * s - 1` is
    /// always strictly below the first recursive call's length `n - n / 2`, a single halving chain
    /// of at most 64 levels evaluates the recurrence without exponential branching.
    const fn hgcd_need_upto(n: usize, t: Thresholds) -> usize {
      if n <= 2 {
        return 0;
      }
      let min_rec = larger(t.hgcd, 3);
      let mut chain = [0usize; 64];
      let mut len = 0;
      let mut cur = n;
      while cur >= min_rec {
        chain[len] = cur;
        len += 1;
        let nxt = cur - cur / 2;
        if nxt >= cur {
          break;
        }
        cur = nxt;
      }
      let mut acc = if cur > 2 {
        hgcd_subdiv_need_upto(cur, cur / 2 + 1, t)
      } else {
        0
      };
      while len > 0 {
        len -= 1;
        let x = chain[len];
        let s = x / 2 + 1;
        let step = hgcd_subdiv_need_upto(x, s, t);
        let p1 = x / 2;
        let n1 = x - p1;
        let adj1 = hgcd_adjust_need_upto(p1, n1, t);
        let n2 = x.saturating_mul(3) / 4 + 1;
        let best_second = if n2 > s + 2 {
          let m2_max = n2.saturating_mul(2) - s.saturating_mul(2) - 1;
          let p2_max = s - 2;
          let m1_limbs = hgcd_matrix_limbs(m2_max);
          let adj2 = hgcd_adjust_need_upto(p2_max, m2_max, t);
          let mmul = matrix_mul_need_upto(hgcd_matrix_cap(x), hgcd_matrix_cap(m2_max), t);
          m1_limbs.saturating_add(larger(acc, larger(adj2, mmul)))
        } else {
          0
        };
        acc = larger(larger(step, acc), larger(adj1, best_second));
      }
      acc
    }

    /// Monotone upper bound on the scratch past `(a, b)` that a long half-GCD outer step in
    /// `gcd_region` touches across all intermediate lengths `<= n` (`p = 2 * an / 3`).
    const fn gcd_hgcd_step_need_upto(n: usize, t: Thresholds) -> usize {
      let p_max = n.saturating_mul(2) / 3;
      let m_max = n - p_max;
      hgcd_matrix_limbs(m_max).saturating_add(larger(
        hgcd_need_upto(m_max, t),
        hgcd_adjust_need_upto(p_max, m_max, t),
      ))
    }

    /// Monotone upper bound on the scratch past `(a, b)` (and `s1` in `inv_mod_in`) that a long
    /// half-GCD outer step in `extended_gcd_in` and `lehmer_invert` touches across all intermediate
    /// lengths `<= cap` (covering both `p = an / 2` on the first step and `p = an / 3` thereafter).
    const fn coseq_hgcd_step_need_upto(cap: usize, t: Thresholds) -> usize {
      let m_max = cap - cap / 3;
      let p_max = cap / 2;
      let mat = hgcd_matrix_limbs(m_max);
      let mat_cap = hgcd_matrix_cap(m_max);
      let rec = hgcd_need_upto(m_max, t);
      let adj = hgcd_adjust_need_upto(p_max, m_max, t);
      let coseq = cap
        .saturating_add(cap.saturating_add(1))
        .saturating_add(multiply_need_upto(mat_cap, cap, t));
      mat.saturating_add(larger(rec, larger(adj, coseq)))
    }

    /// The limbs of working space that `gcd_region` and `gcd_in` reserve for nonzero operands of
    /// `la` and `lb` significant limbs: `a` (`n + 1`), `b` (`n`), and the division-step or
    /// half-GCD buffer.
    const fn gcd_need(la: usize, lb: usize, t: Thresholds) -> usize {
      let n = larger(la, lb);
      if n == 0 {
        return 0;
      }
      let mut base = if n < 2 {
        3
      } else if n < t.division_halves.saturating_mul(2) {
        n.saturating_mul(3).saturating_add(1)
      } else {
        n.saturating_mul(5)
      };
      if n >= t.gcd_long {
        base = larger(
          base,
          n.saturating_mul(2)
            .saturating_add(1)
            .saturating_add(gcd_hgcd_step_need_upto(n, t)),
        );
        if n >= t.division_halves.saturating_mul(2) {
          let bn_bal = n.saturating_add(1).saturating_mul(2) / 3;
          let m_third = n.saturating_add(1) / 3;
          let div_extra = larger(
            divide_halves_need_upto(n + 1 - t.division_halves, t),
            larger(
              bn_bal.saturating_add(multiply_need_upto(bn_bal, bn_bal / 2, t)),
              (n.saturating_add(1).saturating_mul(4) / 3)
                .saturating_add(mul_bal_need_upto(m_third, t)),
            ),
          );
          base = larger(
            base,
            n.saturating_mul(3).saturating_add(2).saturating_add(div_extra),
          );
        }
      }
      base
    }

    /// Closed-form limb bound for `gcd` in a storage of `n` limbs: zero up to 128 bits, where
    /// `gcd_u128` handles every value without working space, `3 * n + 1` below the storages where
    /// the division by halves runs, `5 * n` below `t.gcd_long`, and `6 * n` from there.
    const fn gcd_bound(n: usize, t: Thresholds) -> usize {
      if (Limb::BITS as usize).saturating_mul(n) <= 128 {
        0
      } else if n < t.division_halves.saturating_mul(2) {
        n.saturating_mul(3).saturating_add(1)
      } else if n < t.gcd_long {
        n.saturating_mul(5)
      } else {
        n.saturating_mul(6)
      }
    }

    /// The arrays of the storage that `gcd` declares: none up to 128 bits, four below the storages
    /// where the division by halves runs (`n >= 2` holds there, so `3 * n + 1 <= 4 * n`), five
    /// below `THRESHOLDS.gcd_long`, and six from there.
    const fn gcd_arrays(n: usize) -> usize {
      if (Limb::BITS as usize).saturating_mul(n) <= 128 {
        0
      } else if n < 2 * THRESHOLDS.division_halves {
        4
      } else if n < THRESHOLDS.gcd_long {
        5
      } else {
        6
      }
    }

    /// Computes `gcd(lhs, rhs)` for nonzero trimmed slices `lhs` and `rhs` into `out`, returning
    /// its significant limb count, using `work` of at least `gcd_need(lhs.len(), rhs.len(), t)`
    /// limbs. Equal values are never swapped.
    const fn gcd_region(
      out: &mut [Limb],
      lhs: &[Limb],
      rhs: &[Limb],
      work: &mut [Limb],
      t: Thresholds,
    ) -> usize {
      let (la, lb) = (lhs.len(), rhs.len());
      debug_assert!(
        la >= 1 && lb >= 1 && work.len() >= gcd_need(la, lb, t),
        "invalid gcd_region arguments"
      );
      let n = larger(la, lb);
      let (a, rest) = work.split_at_mut(n + 1);
      let (b, scratch) = rest.split_at_mut(n);
      let (mut an, mut bn) = if matches!(cmp_slices(lhs, rhs), Ordering::Less) {
        let mut i = 0;
        while i < lb {
          a[i] = rhs[i];
          i += 1;
        }
        while i <= n {
          a[i] = 0;
          i += 1;
        }
        let mut j = 0;
        while j < la {
          b[j] = lhs[j];
          j += 1;
        }
        while j < n {
          b[j] = 0;
          j += 1;
        }
        (lb, la)
      } else {
        let mut i = 0;
        while i < la {
          a[i] = lhs[i];
          i += 1;
        }
        while i <= n {
          a[i] = 0;
          i += 1;
        }
        let mut j = 0;
        while j < lb {
          b[j] = rhs[j];
          j += 1;
        }
        while j < n {
          b[j] = 0;
          j += 1;
        }
        (la, lb)
      };

      while bn > 0 {
        if an >= t.gcd_long {
          let p = (2 * an) / 3;
          let m = an - p;
          let s_sub = m / 2 + 1;
          if bn > p + s_sub {
            let (mut mat, hgcd_ws) = init_hgcd_matrix(scratch, m);
            let nn_hgcd = hgcd(
              part_mut(a, p, m),
              part_mut(b, p, m),
              &mut mat,
              hgcd_ws,
              t,
            );
            if nn_hgcd > 0 {
              let nn_adj = hgcd_adjust(
                &mat,
                nn_hgcd,
                a.split_at_mut(an).0,
                b.split_at_mut(an).0,
                p,
                hgcd_ws,
                t,
              );
              an = slice_significant(a.split_at(nn_adj).0);
              bn = slice_significant(b.split_at(nn_adj).0);
              if matches!(cmp_slices(a.split_at(an).0, b.split_at(bn).0), Ordering::Less) {
                let mut k = 0;
                while k < bn {
                  let ai = if k < an { a[k] } else { 0 };
                  a[k] = b[k];
                  b[k] = ai;
                  k += 1;
                }
                (an, bn) = (bn, an);
              }
              continue;
            }
          }
          (an, bn) = rem_step_in_place(a, an, b, bn, scratch, t);
          continue;
        }

        let top_a = Limb::BITS * (an as u32 - 1) + (Limb::BITS - 1 - a[an - 1].leading_zeros());
        if top_a < 128 {
          let g = gcd_u128(slice_to_u128(a.split_at(an).0), slice_to_u128(b.split_at(bn).0));
          let mut k = 0;
          while k < out.len() {
            let shift = Limb::BITS * k as u32;
            out[k] = if shift < 128 { (g >> shift) as Limb } else { 0 };
            k += 1;
          }
          return slice_significant(out);
        }
        let offset = top_a - 127;
        let w1 = window(a.split_at(an).0, offset);
        let w2 = window(b.split_at(bn).0, offset);
        let m = simulate(w1, w2, false);
        if m.steps > 0 {
          let mut j = bn;
          while j < an {
            b[j] = 0;
            j += 1;
          }
          apply_matrix(a.split_at_mut(an).0, b.split_at_mut(an).0, m, m.steps & 1 == 0);
          let prev_len = an;
          an = slice_significant(a.split_at(prev_len).0);
          bn = slice_significant(b.split_at(prev_len).0);
          if bn > 0 && matches!(cmp_slices(a.split_at(an).0, b.split_at(bn).0), Ordering::Less) {
            let mut k = 0;
            while k < bn {
              let ai = if k < an { a[k] } else { 0 };
              a[k] = b[k];
              b[k] = ai;
              k += 1;
            }
            (an, bn) = (bn, an);
          }
        } else {
          (an, bn) = rem_step_in_place(a, an, b, bn, scratch, t);
        }
      }

      let mut i = 0;
      while i < out.len() {
        out[i] = if i < an { a[i] } else { 0 };
        i += 1;
      }
      an
    }

    /// Greatest common divisor of nonzero `lhs` and `rhs` of `la` and `lb` significant limbs,
    /// computed in `work` of at least `gcd_need(la, lb, t)` limbs.
    const fn gcd_in<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
      work: &mut [Limb],
      t: Thresholds,
    ) -> [Limb; N] {
      debug_assert!(
        la >= 1 && lb >= 1 && work.len() >= gcd_need(la, lb, t),
        "the working space is short"
      );
      let mut out = [0; N];
      let limit = smaller(la, lb);
      let _ = gcd_region(
        out.split_at_mut(limit).0,
        lhs.split_at(la).0,
        rhs.split_at(lb).0,
        work,
        t,
      );
      out
    }

    /// `gcd_in` with `K` arrays of the storage as its working space, or with the local buffer for
    /// short operands of a wide storage.
    const fn gcd_on<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
    ) -> [Limb; N] {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } {
        let need = gcd_need(la, lb, THRESHOLDS);
        if need <= LOCAL_LIMBS {
          let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
          return gcd_in(lhs, rhs, la, lb, local.split_at_mut(need).0, THRESHOLDS);
        }
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      gcd_in(lhs, rhs, la, lb, work.as_flattened_mut(), THRESHOLDS)
    }

    /// Greatest common divisor of `lhs` and `rhs`: `0` when both are zero, and the other operand
    /// when one is zero. Operands of at most 128 bits run Stein's binary algorithm in `u128`;
    /// wider ones run subquadratic half-GCD steps from `THRESHOLDS.gcd_long` down to Lehmer's
    /// 128-bit reduction with division steps when a quotient exceeds 64 bits, finishing in `u128`.
    pub(crate) const fn gcd<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> [Limb; N] {
      const { assert!(gcd_bound(N, THRESHOLDS) <= gcd_arrays(N).saturating_mul(N)) };
      let (la, lb) = (significant_limbs(lhs), significant_limbs(rhs));
      if la == 0 {
        return *rhs;
      }
      if lb == 0 {
        return *lhs;
      }
      if let ((a, true), (b, true)) = (low_u128(lhs, 0), low_u128(rhs, 0)) {
        return from_u128(gcd_u128(a, b));
      }
      if const { gcd_arrays(N) == 6 } {
        gcd_on::<N, 6>(lhs, rhs, la, lb)
      } else if const { gcd_arrays(N) == 5 } {
        gcd_on::<N, 5>(lhs, rhs, la, lb)
      } else {
        gcd_on::<N, 4>(lhs, rhs, la, lb)
      }
    }

    /// Greatest common divisor of `lhs` and `rhs`, placing working space according to `place`.
    pub(crate) fn gcd_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      place: Work,
    ) -> [Limb; N] {
      let (la, lb) = (significant_limbs(lhs), significant_limbs(rhs));
      if la == 0 {
        return *rhs;
      }
      if lb == 0 {
        return *lhs;
      }
      if let ((a, true), (b, true)) = (low_u128(lhs, 0), low_u128(rhs, 0)) {
        return from_u128(gcd_u128(a, b));
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { spills(gcd_arrays(N), N) } {
        const { assert!(gcd_bound(N, THRESHOLDS) <= gcd_arrays(N).saturating_mul(N)) };
        let need = gcd_need(la, lb, THRESHOLDS);
        return with_work(need, |work| gcd_in(lhs, rhs, la, lb, work, THRESHOLDS));
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      gcd(lhs, rhs)
    }

    /// Least common multiple of nonzero `a` and `b` of at most 128 bits, checked against `bits`
    /// bits in `N` limbs without working space.
    const fn checked_lcm_u128<const N: usize>(a: u128, b: u128, bits: u32) -> Option<[Limb; N]> {
      let q = a / gcd_u128(a, b);
      let (q0, q1) = (q as u64 as u128, q >> 64);
      let (b0, b1) = (b as u64 as u128, b >> 64);
      let p00 = q0 * b0;
      let w0 = p00 as u64;
      let p01 = q0 * b1 + (p00 >> 64);
      let p10 = q1 * b0 + (p01 as u64 as u128);
      let w1 = p10 as u64;
      let p11 = q1 * b1 + (p01 >> 64) + (p10 >> 64);
      let w2 = p11 as u64;
      let w3 = (p11 >> 64) as u64;
      let mut out = [0; N];
      set_word(&mut out, 0, w0);
      set_word(&mut out, 1, w1);
      set_word(&mut out, 2, w2);
      set_word(&mut out, 3, w3);
      if word(&out, 0) == w0
        && word(&out, 1) == w1
        && word(&out, 2) == w2
        && word(&out, 3) == w3
        && fits_bits(&out, bits)
      {
        Some(out)
      } else {
        None
      }
    }

    /// The limbs of working space that `checked_lcm_bits_in` reserves for operands of `la` and `lb`
    /// significant limbs in a storage of `n_storage` limbs.
    const fn checked_lcm_need(la: usize, lb: usize, n_storage: usize, t: Thresholds) -> usize {
      if la == 0 || lb == 0 {
        return 0;
      }
      let n = larger(la, lb);
      let g_need = gcd_need(la, lb, t);
      let p_need = if n < t.karatsuba {
        if la + lb > n_storage {
          n_storage.saturating_mul(2).saturating_add(1)
        } else {
          la
        }
      } else if la + lb > n_storage {
        n_storage.saturating_mul(4)
      } else {
        la.saturating_add(n.saturating_mul(3))
      };
      larger(g_need, p_need)
    }

    /// Closed-form limb bound for `checked_lcm_bits` in a storage of `n` limbs: zero up to 128
    /// bits, `3 * n + 1` below the Karatsuba threshold, `4 * n` below the storages where the
    /// division by halves runs, `5 * n` below `t.gcd_long`, and `6 * n` from there.
    const fn checked_lcm_bound(n: usize, t: Thresholds) -> usize {
      if (Limb::BITS as usize).saturating_mul(n) <= 128 {
        0
      } else if n < t.karatsuba {
        n.saturating_mul(3).saturating_add(1)
      } else if n < t.division_halves.saturating_mul(2) {
        n.saturating_mul(4)
      } else if n < t.gcd_long {
        n.saturating_mul(5)
      } else {
        n.saturating_mul(6)
      }
    }

    /// The arrays of the storage that `checked_lcm_bits` declares: none up to 128 bits, four below
    /// the storages where the division by halves runs, five below `THRESHOLDS.gcd_long`, and six
    /// from there.
    const fn checked_lcm_arrays(n: usize) -> usize {
      gcd_arrays(n)
    }

    /// Least common multiple of `lhs` and `rhs` of `la` and `lb` significant limbs, checked against
    /// `bits` bits, computed in `work` of at least `checked_lcm_need(la, lb, N, t)` limbs: the
    /// greatest common divisor into `out`, the exact quotient `lhs / gcd` by Hensel's division into
    /// `work`, and the product `(lhs / gcd) * rhs` checked against `bits`.
    const fn checked_lcm_bits_in<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
      bits: u32,
      work: &mut [Limb],
      t: Thresholds,
    ) -> Option<[Limb; N]> {
      if la == 0 || lb == 0 {
        return Some([0; N]);
      }
      debug_assert!(
        work.len() >= checked_lcm_need(la, lb, N, t),
        "the working space is short"
      );
      let mut out = [0; N];
      let limit = smaller(la, lb);
      let gn = gcd_region(
        out.split_at_mut(limit).0,
        lhs.split_at(la).0,
        rhs.split_at(lb).0,
        work,
        t,
      );
      debug_assert!(gn >= 1, "gcd of nonzero operands is zero");
      let shift = match lowest_one(&out) {
        Some(shift) => shift,
        None => 0,
      };
      let (nn, dn) = (shifted_limbs(lhs, shift), shifted_limbs(&out, shift));
      debug_assert!(nn >= dn && dn >= 1, "gcd does not divide lhs");
      let qn_div = nn - dn + 1;
      let dl = smaller(dn, qn_div);
      let (at, sbits) = ((shift / Limb::BITS) as usize, shift % Limb::BITS);
      let (q_buf, rest) = work.split_at_mut(qn_div);
      shift_right_into(q_buf, lhs, at, sbits);
      if dl == 1 {
        let mut d1: [Limb; 1] = [0];
        shift_right_into(&mut d1, &out, at, sbits);
        let inv = inverse_of_odd_limb(d1[0]);
        exact_divide_halves(q_buf, &d1, inv, rest, t);
      } else if sbits == 0 {
        let dp = part(&out, at, dl);
        let inv = inverse_of_odd_limb(dp[0]);
        exact_divide_halves(q_buf, dp, inv, rest, t);
      } else {
        let (dp, div_scratch) = rest.split_at_mut(dl);
        shift_right_into(dp, &out, at, sbits);
        let inv = inverse_of_odd_limb(dp[0]);
        exact_divide_halves(q_buf, dp, inv, div_scratch, t);
      }
      let lq = slice_significant(q_buf);
      if lq + lb >= N + 2 {
        return None;
      }
      out = [0; N];
      let (qp, rest) = work.split_at_mut(lq);
      if lq + lb <= N {
        multiply(out.split_at_mut(lq + lb).0, qp, rhs.split_at(lb).0, rest, t);
        if fits_bits(&out, bits) { Some(out) } else { None }
      } else {
        let (wide, mul_scratch) = rest.split_at_mut(N + 1);
        multiply(wide, qp, rhs.split_at(lb).0, mul_scratch, t);
        if wide[N] != 0 {
          return None;
        }
        let mut i = 0;
        while i < N {
          out[i] = wide[i];
          i += 1;
        }
        if fits_bits(&out, bits) { Some(out) } else { None }
      }
    }

    /// `checked_lcm_bits_in` with `K` arrays of the storage as its working space, or with the
    /// local buffer for short operands of a wide storage.
    const fn checked_lcm_bits_on<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
      bits: u32,
    ) -> Option<[Limb; N]> {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } {
        let need = checked_lcm_need(la, lb, N, THRESHOLDS);
        if need <= LOCAL_LIMBS {
          let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
          return checked_lcm_bits_in(
            lhs,
            rhs,
            la,
            lb,
            bits,
            local.split_at_mut(need).0,
            THRESHOLDS,
          );
        }
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      checked_lcm_bits_in(lhs, rhs, la, lb, bits, work.as_flattened_mut(), THRESHOLDS)
    }

    /// Least common multiple of `lhs` and `rhs` if it is below `2^bits`, or `None` if it is
    /// `2^bits` or more: `Some(0)` when either operand is zero. Requires `bits <= B * N` and both
    /// values below `2^bits`.
    pub(crate) const fn checked_lcm_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> Option<[Limb; N]> {
      const {
        assert!(checked_lcm_bound(N, THRESHOLDS) <= checked_lcm_arrays(N).saturating_mul(N))
      };
      let (la, lb) = (significant_limbs(lhs), significant_limbs(rhs));
      if la == 0 || lb == 0 {
        return Some([0; N]);
      }
      if let ((a, true), (b, true)) = (low_u128(lhs, 0), low_u128(rhs, 0)) {
        return checked_lcm_u128(a, b, bits);
      }
      if const { checked_lcm_arrays(N) == 6 } {
        checked_lcm_bits_on::<N, 6>(lhs, rhs, la, lb, bits)
      } else if const { checked_lcm_arrays(N) == 5 } {
        checked_lcm_bits_on::<N, 5>(lhs, rhs, la, lb, bits)
      } else {
        checked_lcm_bits_on::<N, 4>(lhs, rhs, la, lb, bits)
      }
    }

    /// Least common multiple of `lhs` and `rhs` checked against `bits` bits, placing working space
    /// according to `place`. Requires `bits <= B * N` and both values below `2^bits`.
    pub(crate) fn checked_lcm_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> Option<[Limb; N]> {
      let (la, lb) = (significant_limbs(lhs), significant_limbs(rhs));
      if la == 0 || lb == 0 {
        return Some([0; N]);
      }
      if let ((a, true), (b, true)) = (low_u128(lhs, 0), low_u128(rhs, 0)) {
        return checked_lcm_u128(a, b, bits);
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { spills(checked_lcm_arrays(N), N) } {
        const {
          assert!(checked_lcm_bound(N, THRESHOLDS) <= checked_lcm_arrays(N).saturating_mul(N))
        };
        let need = checked_lcm_need(la, lb, N, THRESHOLDS);
        return with_work(need, |work| {
          checked_lcm_bits_in(lhs, rhs, la, lb, bits, work, THRESHOLDS)
        });
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      checked_lcm_bits(lhs, rhs, bits)
    }

    /// Applies the positive cofactor matrix `m` in place to the cosequence pair `(s0, s1)` of
    /// equal length: `(u1 * s0 + v1 * s1, u2 * s0 + v2 * s1)`.
    const fn apply_cosequence(s0: &mut [Limb], s1: &mut [Limb], m: Cofactors) {
      debug_assert!(s0.len() == s1.len(), "cosequence lengths differ");
      let (mut cs0, mut ct0, mut cs1, mut ct1): (u64, u64, u64, u64) = (0, 0, 0, 0);
      let (mut carry0, mut carry1) = (false, false);
      let mut i = 0;
      while i < s0.len() {
        let (x0, x1) = (s0[i], s1[i]);
        let (p0, next_cs0) = mul_cofactor(x0, m.u1, cs0);
        let (q0, next_ct0) = mul_cofactor(x1, m.v1, ct0);
        let (p1, next_cs1) = mul_cofactor(x0, m.u2, cs1);
        let (q1, next_ct1) = mul_cofactor(x1, m.v2, ct1);
        cs0 = next_cs0;
        ct0 = next_ct0;
        cs1 = next_cs1;
        ct1 = next_ct1;
        let (partial0, first0) = p0.overflowing_add(q0);
        let (sum0, second0) = partial0.overflowing_add(carry0 as Limb);
        s0[i] = sum0;
        carry0 = first0 || second0;
        let (partial1, first1) = p1.overflowing_add(q1);
        let (sum1, second1) = partial1.overflowing_add(carry1 as Limb);
        s1[i] = sum1;
        carry1 = first1 || second1;
        i += 1;
      }
      debug_assert!(
        cs0 == 0 && ct0 == 0 && !carry0 && cs1 == 0 && ct1 == 0 && !carry1,
        "Lehmer cosequence update overflowed"
      );
    }

    /// Divides `a[..an]` by `b[..bn]` (`A >= B > 0`), writing the quotient into `qp` (of length
    /// `an - bn + 1`) and replacing `(a, b)` with `(B, A % B)`. Returns `(new_an, new_bn, qn)`.
    const fn div_rem_step_into_qp(
      qp: &mut [Limb],
      a: &mut [Limb],
      an: usize,
      b: &mut [Limb],
      bn: usize,
      scratch: &mut [Limb],
      t: Thresholds,
    ) -> (usize, usize, usize) {
      debug_assert!(
        an >= bn && bn >= 1 && qp.len() == an - bn + 1,
        "invalid quotient division step lengths"
      );
      if bn == 1 {
        let d = b[0];
        let rem = div_rem_limb_in_place(a.split_at_mut(an).0, d);
        let mut i = 0;
        while i < an {
          qp[i] = a[i];
          i += 1;
        }
        let qn = slice_significant(qp);
        a[0] = d;
        b[0] = rem;
        return (1, (rem != 0) as usize, qn);
      }
      if an == bn {
        let (az, bz) = (a[an - 1].leading_zeros(), b[bn - 1].leading_zeros());
        if bz < az + Limb::BITS / 2 {
          if az == bz {
            let borrow = sub_assign(a.split_at_mut(bn).0, b.split_at(bn).0);
            debug_assert!(!borrow, "same-bit-length remainder borrowed");
            qp[0] = 1;
          } else {
            let mut est = top_bits(a[an - 1], a[an - 2], az) / top_bits(b[bn - 1], b[bn - 2], az);
            if submul_limb(a.split_at_mut(bn).0, 0, b, bn, est) != 0 {
              est -= 1;
              let carry = add_back(a.split_at_mut(bn).0, 0, b.split_at(bn).0);
              debug_assert!(carry, "the add-back cancels the borrow");
            }
            qp[0] = est;
          }
          let mut i = 0;
          while i < bn {
            (a[i], b[i]) = (b[i], a[i]);
            i += 1;
          }
          return (bn, slice_significant(b.split_at(bn).0), 1);
        }
      }
      let shift = b[bn - 1].leading_zeros();
      let (dp, halves_scratch) = scratch.split_at_mut(bn);
      let lost = shift_left_into(dp, b, bn, shift);
      debug_assert!(lost == 0, "normalization dropped divisor bits");
      let top = if shift == 0 {
        0
      } else {
        shl_assign(a.split_at_mut(an).0, shift)
      };
      a[an] = top;
      let nn = if top != 0 { an + 1 } else { an };
      let q_low = nn - bn;
      let v = reciprocal_pair(dp[bn - 1], dp[bn - 2]);
      let high = if bn >= t.division_halves && an >= bn + t.division_halves {
        divide_by_halves(
          qp.split_at_mut(q_low).0,
          a.split_at_mut(nn).0,
          dp,
          v,
          halves_scratch,
          t,
        )
      } else {
        let high = divide_schoolbook(a.split_at_mut(nn).0, dp, v);
        let mut j = 0;
        while j < q_low {
          qp[j] = a[bn + j];
          j += 1;
        }
        high
      };
      if q_low < qp.len() {
        qp[q_low] = high;
      } else {
        debug_assert!(high == 0, "shifted dividend produced extra quotient limb");
      }
      let mut i = 0;
      while i < bn {
        let mut rem_limb = a[i] >> shift;
        if shift > 0 && i + 1 < bn {
          rem_limb |= a[i + 1] << (Limb::BITS - shift);
        }
        a[i] = b[i];
        b[i] = rem_limb;
        i += 1;
      }
      (bn, slice_significant(b.split_at(bn).0), slice_significant(qp))
    }

    /// Writes `value >> shift` into `out`, padding with zero limbs past `value`.
    const fn shift_right_padded(out: &mut [Limb], value: &[Limb], shift: u32) {
      let (at, bits) = ((shift / Limb::BITS) as usize, shift % Limb::BITS);
      let mut i = 0;
      while i < out.len() {
        let src = at.saturating_add(i);
        let mut limb = if src < value.len() {
          value[src] >> bits
        } else {
          0
        };
        if bits > 0 && src + 1 < value.len() {
          limb |= value[src + 1] << (Limb::BITS - bits);
        }
        out[i] = limb;
        i += 1;
      }
    }

    /// Extended greatest common divisor of `a` and `b` of at most 128 bits without working space,
    /// placing `x` and `y` in two's complement over `N` limbs.
    const fn extended_gcd_u128<const N: usize>(
      mut a: u128,
      mut b: u128,
    ) -> ([Limb; N], [Limb; N], [Limb; N]) {
      if a == 0 && b == 0 {
        return ([0; N], [0; N], [0; N]);
      }
      let (mut s0, mut s1): (u128, u128) = (1, 0);
      let (mut t0, mut t1): (u128, u128) = (0, 1);
      let mut even = true;
      if a < b {
        (a, b) = (b, a);
        (s0, s1) = (s1, s0);
        (t0, t1) = (t1, t0);
        even = false;
      }
      while b != 0 {
        let d1 = a - b;
        let (q, r) = if d1 < b {
          (1, d1)
        } else {
          let d2 = d1 - b;
          if d2 < b {
            (2, d2)
          } else {
            let d3 = d2 - b;
            if d3 < b {
              (3, d3)
            } else {
              (a / b, a % b)
            }
          }
        };
        a = b;
        b = r;
        (s0, s1) = (s1, s0 + q * s1);
        (t0, t1) = (t1, t0 + q * t1);
        even = !even;
      }
      let gcd = from_u128(a);
      let mut x = from_u128(s0);
      if !even {
        x = overflowing_sub(&[0; N], &x).0;
      }
      let mut y = from_u128(t0);
      if even {
        y = overflowing_sub(&[0; N], &y).0;
      }
      (gcd, x, y)
    }

    /// The limbs of working space that `extended_gcd_in` reserves for operands of `la` and `lb`
    /// significant limbs: the cosequence pair lives in two of the three return arrays, while
    /// `work` holds `a` (`n + 1`), `b` (`n`), and the step scratch in Phase 1, or the shifted
    /// operand, low product and Mulders scratch (`2 * n + low_product_need(n, t)`) in Phase 2.
    const fn extended_gcd_need(la: usize, lb: usize, t: Thresholds) -> usize {
      if la == 0 || lb == 0 {
        return 0;
      }
      let n = larger(la, lb);
      let two_div = t.division_halves.saturating_mul(2);
      let mut phase1 = if n < smaller(t.karatsuba, two_div) {
        n.saturating_mul(4).saturating_add(2)
      } else {
        n.saturating_mul(6)
      };
      if n >= two_div {
        let bn_bal = n.saturating_add(1).saturating_mul(2) / 3;
        let m_third = n.saturating_add(1) / 3;
        let div_extra = larger(
          divide_halves_need_upto(n + 1 - t.division_halves, t),
          larger(
            bn_bal.saturating_add(multiply_need_upto(bn_bal, bn_bal / 2, t)),
            (n.saturating_add(1).saturating_mul(4) / 3)
              .saturating_add(mul_bal_need_upto(m_third, t)),
          ),
        );
        phase1 = larger(
          phase1,
          n.saturating_mul(3).saturating_add(2).saturating_add(div_extra),
        );
      }
      if n.saturating_add(1) >= t.karatsuba.saturating_mul(2) {
        let a_mid = n.saturating_add(1).saturating_mul(2) / 3;
        let s_third = n.saturating_add(1) / 3;
        let base = n.saturating_mul(3).saturating_add(2);
        let mul_a = base
          .saturating_add(a_mid)
          .saturating_add(multiply_need_upto(a_mid, n.saturating_add(1) / 2, t));
        let mul_b = base
          .saturating_add(n.saturating_add(1).saturating_add(s_third))
          .saturating_add(mul_bal_need_upto(s_third, t));
        phase1 = larger(phase1, larger(mul_a, mul_b));
      }
      if n >= t.gcdext_long {
        phase1 = larger(
          phase1,
          n.saturating_mul(2)
            .saturating_add(1)
            .saturating_add(coseq_hgcd_step_need_upto(n, t)),
        );
      }
      larger(
        phase1,
        n.saturating_mul(2).saturating_add(low_product_need(n, t)),
      )
    }

    /// Closed-form limb bound for `extended_gcd` in a storage of `n` limbs: zero up to 128 bits,
    /// `4 * n + 2` below the product and halves thresholds, `6 * n` below `t.gcdext_long`, and
    /// `9 * n` from there.
    const fn extended_gcd_bound(n: usize, t: Thresholds) -> usize {
      if (Limb::BITS as usize).saturating_mul(n) <= 128 {
        0
      } else if n < smaller(
        t.karatsuba,
        smaller(t.low_product, t.division_halves.saturating_mul(2)),
      ) {
        n.saturating_mul(4).saturating_add(2)
      } else if n < t.gcdext_long {
        n.saturating_mul(6)
      } else {
        n.saturating_mul(9)
      }
    }

    /// The arrays of the storage that `extended_gcd` declares: none up to 128 bits, five below the
    /// product and halves thresholds (`n >= 2` holds there, so `4 * n + 2 <= 5 * n`), six below
    /// `THRESHOLDS.gcdext_long`, and nine from there.
    const fn extended_gcd_arrays(n: usize) -> usize {
      if (Limb::BITS as usize).saturating_mul(n) <= 128 {
        0
      } else if n
        < smaller(
          THRESHOLDS.karatsuba,
          smaller(THRESHOLDS.low_product, 2 * THRESHOLDS.division_halves),
        )
      {
        5
      } else if n < THRESHOLDS.gcdext_long {
        6
      } else {
        9
      }
    }

    /// Extended greatest common divisor `(gcd, x, y)` of `lhs` and `rhs` of `la` and `lb`
    /// significant limbs, with `x` and `y` in two's complement over `N` limbs, computed in `work`
    /// of at least `extended_gcd_need(la, lb, t)` limbs: tracks one cosequence through half-GCD and
    /// Lehmer reduction and derives the second coefficient via a low product and Hensel's exact
    /// division.
    const fn extended_gcd_in<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
      work: &mut [Limb],
      t: Thresholds,
    ) -> ([Limb; N], [Limb; N], [Limb; N]) {
      if la == 0 && lb == 0 {
        return ([0; N], [0; N], [0; N]);
      }
      if lb == 0 {
        return (*lhs, one(), [0; N]);
      }
      if la == 0 {
        return (*rhs, [0; N], one());
      }
      debug_assert!(
        work.len() >= extended_gcd_need(la, lb, t),
        "the working space is short"
      );
      let n = larger(la, lb);
      let za = match lowest_one(lhs) {
        Some(z) => z,
        None => 0,
      };
      let zb = match lowest_one(rhs) {
        Some(z) => z,
        None => 0,
      };
      let c = if za < zb { za } else { zb };
      let track_lhs = zb == c;

      let mut gcd = [0; N];
      let mut x = [0; N];
      let mut y = [0; N];
      if track_lhs {
        x[0] = 1;
      } else {
        y[0] = 1;
      }
      let mut even = true;

      let (an, bn) = {
        let (a, rest) = work.split_at_mut(n + 1);
        let (b, step_work) = rest.split_at_mut(n);
        let mut i = 0;
        while i < la {
          a[i] = lhs[i];
          i += 1;
        }
        while i <= n {
          a[i] = 0;
          i += 1;
        }
        let mut j = 0;
        while j < lb {
          b[j] = rhs[j];
          j += 1;
        }
        while j < n {
          b[j] = 0;
          j += 1;
        }
        let (mut an, mut bn) = (la, lb);
        if matches!(cmp_slices(a.split_at(an).0, b.split_at(bn).0), Ordering::Less) {
          let mut k = 0;
          while k < bn {
            (a[k], b[k]) = (b[k], a[k]);
            k += 1;
          }
          (an, bn) = (bn, an);
          let mut k = 0;
          while k < n {
            (x[k], y[k]) = (y[k], x[k]);
            k += 1;
          }
          even = !even;
        }

        let mut first_hgcd = true;
        while bn > 0 {
          if an >= t.gcdext_long {
            let p = if first_hgcd { an / 2 } else { an / 3 };
            first_hgcd = false;
            let m = an - p;
            let s_sub = m / 2 + 1;
            if bn > p + s_sub {
              let (mut mat, hgcd_ws) = init_hgcd_matrix(step_work, m);
              let nn_hgcd = hgcd(
                part_mut(a, p, m),
                part_mut(b, p, m),
                &mut mat,
                hgcd_ws,
                t,
              );
              if nn_hgcd > 0 {
                let nn_adj = hgcd_adjust(
                  &mat,
                  nn_hgcd,
                  a.split_at_mut(an).0,
                  b.split_at_mut(an).0,
                  p,
                  hgcd_ws,
                  t,
                );
                an = slice_significant(a.split_at(nn_adj).0);
                bn = slice_significant(b.split_at(nn_adj).0);
                apply_matrix_cosequence(
                  x.split_at_mut(n).0,
                  y.split_at_mut(n).0,
                  &mat,
                  hgcd_ws,
                  t,
                );
                let swap_slots = match cmp_slices(a.split_at(an).0, b.split_at(bn).0) {
                  Ordering::Greater => false,
                  Ordering::Less => true,
                  Ordering::Equal => matrix_col0_gt_col1(&mat),
                };
                if swap_slots {
                  let top_len = larger(an, bn);
                  let mut k = 0;
                  while k < top_len {
                    let ai = if k < an { a[k] } else { 0 };
                    let bi = if k < bn { b[k] } else { 0 };
                    a[k] = bi;
                    b[k] = ai;
                    k += 1;
                  }
                  (an, bn) = (bn, an);
                  let mut k = 0;
                  while k < n {
                    (x[k], y[k]) = (y[k], x[k]);
                    k += 1;
                  }
                  even = !even;
                }
                continue;
              }
            }
            let qn_max = an - bn + 1;
            let (qp, div_rest) = step_work.split_at_mut(qn_max);
            let qn;
            (an, bn, qn) = div_rem_step_into_qp(qp, a, an, b, bn, div_rest, t);
            let sn = slice_significant(y.split_at(n).0);
            if sn == 0 {
              let mut k = 0;
              while k < n {
                (x[k], y[k]) = (y[k], x[k]);
                k += 1;
              }
            } else {
              debug_assert!(qn + sn <= n + 1, "cosequence product exceeds n + 1 limbs");
              let (prod, mul_scratch) = div_rest.split_at_mut(qn + sn);
              multiply(prod, qp.split_at(qn).0, y.split_at(sn).0, mul_scratch, t);
              if qn + sn == n + 1 {
                debug_assert!(prod[n] == 0, "cosequence product overflowed n limbs");
              }
              let prod_len = smaller(qn + sn, n);
              let carry = add_assign(x.split_at_mut(n).0, prod.split_at(prod_len).0);
              debug_assert!(!carry, "cosequence addition overflowed n limbs");
              let mut k = 0;
              while k < n {
                (x[k], y[k]) = (y[k], x[k]);
                k += 1;
              }
            }
            even = !even;
            continue;
          }

          let top_a =
            Limb::BITS * (an as u32 - 1) + (Limb::BITS - 1 - a[an - 1].leading_zeros());
          let m = if top_a < 128 {
            simulate(
              slice_to_u128(a.split_at(an).0),
              slice_to_u128(b.split_at(bn).0),
              true,
            )
          } else {
            let offset = top_a - 127;
            simulate(
              window(a.split_at(an).0, offset),
              window(b.split_at(bn).0, offset),
              false,
            )
          };
          if m.steps > 0 {
            let mut k = bn;
            while k < an {
              b[k] = 0;
              k += 1;
            }
            let step_even = m.steps & 1 == 0;
            apply_matrix(a.split_at_mut(an).0, b.split_at_mut(an).0, m, step_even);
            let prev_len = an;
            an = slice_significant(a.split_at(prev_len).0);
            bn = slice_significant(b.split_at(prev_len).0);
            apply_cosequence(x.split_at_mut(n).0, y.split_at_mut(n).0, m);
            if !step_even {
              even = !even;
            }
            if bn > 0
              && matches!(cmp_slices(a.split_at(an).0, b.split_at(bn).0), Ordering::Less)
            {
              let mut k = 0;
              while k < bn {
                let ai = if k < an { a[k] } else { 0 };
                a[k] = b[k];
                b[k] = ai;
                k += 1;
              }
              (an, bn) = (bn, an);
              let mut k = 0;
              while k < n {
                (x[k], y[k]) = (y[k], x[k]);
                k += 1;
              }
              even = !even;
            }
          } else {
            let qn_max = an - bn + 1;
            let (qp, div_rest) = step_work.split_at_mut(qn_max);
            let qn;
            (an, bn, qn) = div_rem_step_into_qp(qp, a, an, b, bn, div_rest, t);
            let sn = slice_significant(y.split_at(n).0);
            if sn == 0 {
              let mut k = 0;
              while k < n {
                (x[k], y[k]) = (y[k], x[k]);
                k += 1;
              }
            } else {
              debug_assert!(qn + sn <= n + 1, "cosequence product exceeds n + 1 limbs");
              let (prod, mul_scratch) = div_rest.split_at_mut(qn + sn);
              multiply(prod, qp.split_at(qn).0, y.split_at(sn).0, mul_scratch, t);
              if qn + sn == n + 1 {
                debug_assert!(prod[n] == 0, "cosequence product overflowed n limbs");
              }
              let prod_len = smaller(qn + sn, n);
              let carry = add_assign(x.split_at_mut(n).0, prod.split_at(prod_len).0);
              debug_assert!(!carry, "cosequence addition overflowed n limbs");
              let mut k = 0;
              while k < n {
                (x[k], y[k]) = (y[k], x[k]);
                k += 1;
              }
            }
            even = !even;
          }
        }

        let mut k = 0;
        while k < an {
          gcd[k] = a[k];
          k += 1;
        }
        (an, bn)
      };
      let _ = bn;

      // `y[..n]` holds the unsigned magnitude `|s0|` for `low_product`; `x` becomes the signed
      // tracked coefficient in two's complement over `N` limbs.
      let mut k = 0;
      while k < n {
        y[k] = x[k];
        k += 1;
      }
      while k < N {
        y[k] = 0;
        k += 1;
      }
      let neg = if track_lhs { !even } else { even };
      if neg {
        let mut carry = true;
        let mut i = 0;
        while i < n {
          let (limb, ovf) = (!x[i]).overflowing_add(carry as Limb);
          x[i] = limb;
          carry = ovf;
          i += 1;
        }
      }
      let fill_x = if x[n - 1] >> (Limb::BITS - 1) != 0 {
        Limb::MAX
      } else {
        0
      };
      let mut i = n;
      while i < N {
        x[i] = fill_x;
        i += 1;
      }

      let (other, divisor) = if track_lhs {
        (lhs.split_at(la).0, rhs.split_at(lb).0)
      } else {
        (rhs.split_at(lb).0, lhs.split_at(la).0)
      };
      {
        let (o_shifted, rest) = work.split_at_mut(n);
        let (low, lp_scratch) = rest.split_at_mut(n);
        shift_right_padded(o_shifted, other, c);
        low_product(low, o_shifted, y.split_at(n).0, lp_scratch, t);
        shift_right_padded(y.split_at_mut(n).0, gcd.split_at(an).0, c);
        if neg {
          add_n(y.split_at_mut(n).0, low);
        } else {
          sub_assign(y.split_at_mut(n).0, low);
        }
      }
      {
        let (d_buf, div_scratch) = work.split_at_mut(n);
        shift_right_padded(d_buf, divisor, c);
        let dn = slice_significant(d_buf);
        debug_assert!(dn >= 1 && d_buf[0] & 1 == 1, "shifted divisor is not odd");
        let inv = inverse_of_odd_limb(d_buf[0]);
        exact_divide_halves(
          y.split_at_mut(n).0,
          d_buf.split_at(dn).0,
          inv,
          div_scratch,
          t,
        );
      }
      let fill_y = if y[n - 1] >> (Limb::BITS - 1) != 0 {
        Limb::MAX
      } else {
        0
      };
      let mut j = n;
      while j < N {
        y[j] = fill_y;
        j += 1;
      }
      let _ = an;

      if track_lhs { (gcd, x, y) } else { (gcd, y, x) }
    }

    /// `extended_gcd_in` with `K` arrays of the storage as its working space, or with the local
    /// buffer for short operands of a wide storage.
    const fn extended_gcd_on<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
    ) -> ([Limb; N], [Limb; N], [Limb; N]) {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } {
        let need = extended_gcd_need(la, lb, THRESHOLDS);
        if need <= LOCAL_LIMBS {
          let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
          return extended_gcd_in(lhs, rhs, la, lb, local.split_at_mut(need).0, THRESHOLDS);
        }
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      extended_gcd_in(lhs, rhs, la, lb, work.as_flattened_mut(), THRESHOLDS)
    }

    /// Extended greatest common divisor `(gcd, x, y)` of `lhs` and `rhs`, with `x` and `y` in
    /// two's complement over `N` limbs satisfying `gcd = lhs * x + rhs * y` (and `(0, 0, 0)` when
    /// both operands are zero). Requires `B * N >= 2` when either operand is nonzero.
    pub(crate) const fn extended_gcd<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
    ) -> ([Limb; N], [Limb; N], [Limb; N]) {
      const {
        assert!(extended_gcd_bound(N, THRESHOLDS) <= extended_gcd_arrays(N).saturating_mul(N))
      };
      let (la, lb) = (significant_limbs(lhs), significant_limbs(rhs));
      if la == 0 && lb == 0 {
        return ([0; N], [0; N], [0; N]);
      }
      if lb == 0 {
        return (*lhs, one(), [0; N]);
      }
      if la == 0 {
        return (*rhs, [0; N], one());
      }
      if let ((a, true), (b, true)) = (low_u128(lhs, 0), low_u128(rhs, 0)) {
        return extended_gcd_u128(a, b);
      }
      if const { extended_gcd_arrays(N) == 9 } {
        extended_gcd_on::<N, 9>(lhs, rhs, la, lb)
      } else if const { extended_gcd_arrays(N) == 6 } {
        extended_gcd_on::<N, 6>(lhs, rhs, la, lb)
      } else {
        extended_gcd_on::<N, 5>(lhs, rhs, la, lb)
      }
    }

    /// Extended greatest common divisor `(gcd, x, y)` of `lhs` and `rhs`, placing working space
    /// according to `place`.
    pub(crate) fn extended_gcd_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      place: Work,
    ) -> ([Limb; N], [Limb; N], [Limb; N]) {
      let (la, lb) = (significant_limbs(lhs), significant_limbs(rhs));
      if la == 0 && lb == 0 {
        return ([0; N], [0; N], [0; N]);
      }
      if lb == 0 {
        return (*lhs, one(), [0; N]);
      }
      if la == 0 {
        return (*rhs, [0; N], one());
      }
      if let ((a, true), (b, true)) = (low_u128(lhs, 0), low_u128(rhs, 0)) {
        return extended_gcd_u128(a, b);
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { spills(extended_gcd_arrays(N), N) } {
        const {
          assert!(extended_gcd_bound(N, THRESHOLDS) <= extended_gcd_arrays(N).saturating_mul(N))
        };
        let need = extended_gcd_need(la, lb, THRESHOLDS);
        return with_work(need, |work| {
          extended_gcd_in(lhs, rhs, la, lb, work, THRESHOLDS)
        });
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      extended_gcd(lhs, rhs)
    }

    /// The quotient and the remainder of `lhs / rhs`, and `false`, which no unsigned quotient
    /// overflows, or `None` if `rhs` is zero. The quotient and the remainder are at most `lhs`, so
    /// `bits` does not change them; it gives every width the signature of the upper layer.
    pub(crate) const fn div_rem_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      _bits: u32,
    ) -> Option<([Limb; N], [Limb; N], bool)> {
      // A zero divisor gives `None` and never reaches `div_rem`, which panics on one.
      if is_zero(rhs) {
        return None;
      }
      let (quotient, remainder) = div_rem(lhs, rhs);
      Some((quotient, remainder, false))
    }

    /// `div_rem_bits` placing working space according to `place`.
    pub(crate) fn div_rem_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      _bits: u32,
      place: Work,
    ) -> Option<([Limb; N], [Limb; N], bool)> {
      if is_zero(rhs) {
        return None;
      }
      let (quotient, remainder) = div_rem_at(lhs, rhs, place);
      Some((quotient, remainder, false))
    }

    /// The Euclidean quotient and remainder of `lhs / rhs`, those of the division rounded toward
    /// zero for unsigned values, as [`div_rem_bits`] gives them.
    #[inline]
    pub(crate) const fn div_rem_euclid_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> Option<([Limb; N], [Limb; N], bool)> {
      div_rem_bits(lhs, rhs, bits)
    }

    /// `div_rem_euclid_bits` placing working space according to `place`.
    #[inline]
    pub(crate) fn div_rem_euclid_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> Option<([Limb; N], [Limb; N], bool)> {
      div_rem_bits_at(lhs, rhs, bits, place)
    }

    /// `lhs / rhs` rounded down, and `false`, or `None` if `rhs` is zero.
    pub(crate) const fn div_floor_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> Option<([Limb; N], bool)> {
      match div_rem_bits(lhs, rhs, bits) {
        Some((quotient, _, overflow)) => Some((quotient, overflow)),
        None => None,
      }
    }

    /// `div_floor_bits` placing working space according to `place`.
    pub(crate) fn div_floor_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> Option<([Limb; N], bool)> {
      match div_rem_bits_at(lhs, rhs, bits, place) {
        Some((quotient, _, overflow)) => Some((quotient, overflow)),
        None => None,
      }
    }

    /// Rounds an unsigned `(quotient, remainder, overflow)` up by one when `remainder` is
    /// nonzero.
    #[inline]
    const fn finish_div_ceil<const N: usize>(
      division: Option<([Limb; N], [Limb; N], bool)>,
    ) -> Option<([Limb; N], bool)> {
      match division {
        // A nonzero remainder needs `rhs >= 2`, so the quotient is at most half of `lhs` and one
        // more does not overflow.
        Some((quotient, remainder, _)) if !is_zero(&remainder) => {
          Some((overflowing_add(&quotient, &one()).0, false))
        }
        Some((quotient, _, overflow)) => Some((quotient, overflow)),
        None => None,
      }
    }

    /// `lhs / rhs` rounded up, and `false`, or `None` if `rhs` is zero.
    pub(crate) const fn div_ceil_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> Option<([Limb; N], bool)> {
      finish_div_ceil(div_rem_bits(lhs, rhs, bits))
    }

    /// `div_ceil_bits` placing working space according to `place`.
    pub(crate) fn div_ceil_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> Option<([Limb; N], bool)> {
      finish_div_ceil(div_rem_bits_at(lhs, rhs, bits, place))
    }

    /// Adds `rhs - remainder` to `lhs` within `bits` bits when `remainder` is nonzero.
    #[inline]
    const fn finish_next_multiple_of<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      remainder: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], bool) {
      if is_zero(remainder) {
        return (*lhs, false);
      }
      // `rhs - remainder` is below `rhs`, so it does not borrow and has `bits` bits.
      overflowing_add_bits(lhs, &overflowing_sub(rhs, remainder).0, bits)
    }

    /// The smallest multiple of `rhs` at least `lhs`, wrapped to `bits` bits, and whether it is
    /// `2^bits` or more, or `None` if `rhs` is zero. Requires `bits <= B * N` and both values below
    /// `2^bits`.
    pub(crate) const fn next_multiple_of_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> Option<([Limb; N], bool)> {
      if is_zero(rhs) {
        return None;
      }
      let remainder = div_rem(lhs, rhs).1;
      Some(finish_next_multiple_of(lhs, rhs, &remainder, bits))
    }

    /// `next_multiple_of_bits` placing working space according to `place`.
    pub(crate) fn next_multiple_of_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> Option<([Limb; N], bool)> {
      if is_zero(rhs) {
        return None;
      }
      let remainder = div_rem_at(lhs, rhs, place).1;
      Some(finish_next_multiple_of(lhs, rhs, &remainder, bits))
    }

    /// Returns `true` if `lhs` is a multiple of `rhs`: if `lhs / rhs` leaves no remainder, or if
    /// both are zero.
    pub(crate) const fn is_multiple_of<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> bool {
      if is_zero(rhs) {
        is_zero(lhs)
      } else {
        is_zero(&div_rem(lhs, rhs).1)
      }
    }

    /// `is_multiple_of` placing working space according to `place`.
    pub(crate) fn is_multiple_of_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      place: Work,
    ) -> bool {
      if is_zero(rhs) {
        is_zero(lhs)
      } else {
        is_zero(&div_rem_at(lhs, rhs, place).1)
      }
    }

    /// `lhs / rhs` if `rhs` divides `lhs`, or `None` if `rhs` is zero or the division leaves a
    /// remainder.
    pub(crate) const fn checked_div_exact_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> Option<[Limb; N]> {
      match div_rem_bits(lhs, rhs, bits) {
        Some((quotient, remainder, false)) if is_zero(&remainder) => Some(quotient),
        _ => None,
      }
    }

    /// `checked_div_exact_bits` placing working space according to `place`.
    pub(crate) fn checked_div_exact_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> Option<[Limb; N]> {
      match div_rem_bits_at(lhs, rhs, bits, place) {
        Some((quotient, remainder, false)) if is_zero(&remainder) => Some(quotient),
        _ => None,
      }
    }

    /// The inverse of the odd limb `d` modulo `2^B`: the limb `x` with `d * x = 1` modulo `2^B`.
    const fn inverse_of_odd_limb(d: Limb) -> Limb {
      // `3d xor 2` is the inverse modulo `2^5` of every odd `d`, and each step of Newton's
      // iteration doubles the number of low bits that are right.
      let mut inverse = d.wrapping_mul(3) ^ 2;
      let mut right = 5;
      while right < Limb::BITS {
        inverse = inverse.wrapping_mul(Limb::wrapping_sub(2, d.wrapping_mul(inverse)));
        right *= 2;
      }
      inverse
    }

    /// Writes the `out.len()` limbs of `value` from limb `at` on, shifted right by `shift` bits,
    /// to `out`: the low bits of each limb above come down into the one below, and beyond `value`
    /// there are none. Requires `shift < B` and `at + out.len() <= value.len()`.
    const fn shift_right_into(out: &mut [Limb], value: &[Limb], at: usize, shift: u32) {
      let mut i = 0;
      while i < out.len() {
        out[i] = value[at + i] >> shift;
        // A shift of zero takes no bits from the limb above, and the shift by `B` bits would
        // overflow.
        if shift > 0 && at + i + 1 < value.len() {
          out[i] |= value[at + i + 1] << (Limb::BITS - shift);
        }
        i += 1;
      }
    }

    /// The significant limbs of `value >> shift`, computed without the shift, and without `B * N`,
    /// which a 16-bit `usize` does not hold at the widest storages.
    const fn shifted_limbs<const N: usize>(value: &[Limb; N], shift: u32) -> usize {
      let len = significant_limbs(value);
      let (at, bits) = ((shift / Limb::BITS) as usize, shift % Limb::BITS);
      if len <= at {
        0
      } else if value[len - 1] >> bits != 0 {
        len - at
      } else {
        len - at - 1
      }
    }

    /// Divides `np` by `dp` modulo `2^(B * np.len())` in place, leaving the quotient in `np`: each
    /// step finds the limb that clears the lowest limb of what remains, from `dp[0]` odd and its
    /// inverse modulo `2^B`. Requires `1 <= dp.len() <= np.len()`.
    const fn exact_divide_schoolbook(np: &mut [Limb], dp: &[Limb], inverse: Limb) {
      let (n, m) = (np.len(), dp.len());
      debug_assert!(
        m >= 1 && m <= n && dp[0] & 1 == 1 && dp[0].wrapping_mul(inverse) == 1,
        "invalid exact schoolbook arguments"
      );
      let mut i = 0;
      while i < n {
        let q = np[i].wrapping_mul(inverse);
        // The limbs from `n` up take no part in the quotient, and the last step writes straight to
        // `np[n - 1]`.
        if i + 1 < n {
          let len = smaller(m, n - i);
          let mut carry = submul_limb(np, i, dp, len, q);
          let mut k = i + len;
          while k < n && carry != 0 {
            let (difference, borrow) = np[k].overflowing_sub(carry);
            np[k] = difference;
            carry = borrow as Limb;
            k += 1;
          }
          debug_assert!(np[i] == 0, "Hensel step did not clear the limb");
        }
        np[i] = q;
        i += 1;
      }
    }

    /// Divides `np` by `dp` modulo `2^(B * np.len())` in place, leaving the quotient in `np`, by
    /// halves from `t.hensel_halves` limbs (GMP's `mpn_dcpi1_bdiv_q`), where `dp[0]` is odd with
    /// `inverse` its inverse modulo `2^B`. Requires `1 <= dp.len() <= np.len()` and `scratch` to
    /// hold at least `exact_divide_need(np.len(), dp.len(), t)` limbs.
    const fn exact_divide_halves(
      np: &mut [Limb],
      dp: &[Limb],
      inverse: Limb,
      scratch: &mut [Limb],
      t: Thresholds,
    ) {
      let (n, m) = (np.len(), dp.len());
      debug_assert!(m >= 1 && m <= n, "invalid Hensel halves lengths");
      if n < t.hensel_halves {
        exact_divide_schoolbook(np, dp, inverse);
        return;
      }
      let h = n - n / 2;
      let (lo, hi) = np.split_at_mut(h);
      let len0 = smaller(m, h);
      exact_divide_halves(lo, dp.split_at(len0).0, inverse, scratch, t);
      // `hi` loses limbs `h..n` of `lo * dp`, split into the product by `dp[..len0]` and the low
      // product by `dp[h..]`. Borrows out of `hi` are modulo `2^(B * n)`.
      {
        let (prod, rest) = scratch.split_at_mut(h + len0);
        multiply(prod, lo, dp.split_at(len0).0, rest, t);
        let k = smaller(len0, n - h);
        if k > 0 {
          sub_assign(hi, part(prod, h, k));
        }
      }
      let mn = smaller(m, n);
      let len1 = if mn > h { mn - h } else { 0 };
      if len1 == n - h {
        let (low, rest) = scratch.split_at_mut(n - h);
        low_product(low, lo.split_at(n - h).0, part(dp, h, n - h), rest, t);
        sub_assign(hi, low);
      } else if len1 > 0 {
        let (prod, rest) = scratch.split_at_mut(n - h + len1);
        multiply(prod, lo.split_at(n - h).0, part(dp, h, len1), rest, t);
        sub_assign(hi, prod.split_at(n - h).0);
      }
      exact_divide_halves(hi, dp.split_at(smaller(m, n - h)).0, inverse, scratch, t);
    }

    /// At least the scratch limbs that `exact_divide_halves` touches for a quotient of `n` limbs
    /// and a divisor of `m` limbs.
    const fn exact_divide_need(n: usize, m: usize, t: Thresholds) -> usize {
      if n < t.hensel_halves {
        return 0;
      }
      let h = n - n / 2;
      let len0 = smaller(m, h);
      let mn = smaller(m, n);
      let len1 = if mn > h { mn - h } else { 0 };
      let high_part = if len1 == n - h {
        (n - h) + low_product_need(n - h, t)
      } else if len1 > 0 {
        (n - h + len1) + multiply_need(n - h, len1, t)
      } else {
        0
      };
      larger(
        larger(
          exact_divide_need(h, len0, t),
          h + len0 + multiply_need(h, len0, t),
        ),
        larger(high_part, exact_divide_need(n - h, smaller(m, n - h), t)),
      )
    }

    /// The limbs of working space that `exact_quotient_in` uses for a quotient of `qn` limbs by a
    /// divisor whose `dl` low limbs count, shifted by a count of bits that is not a multiple of
    /// `B` where `bit_shift`: the shifted divisor, where it has two limbs or more and a bit shift,
    /// and the scratch of the division by halves.
    const fn exact_quotient_need(qn: usize, dl: usize, bit_shift: bool, t: Thresholds) -> usize {
      let divisor = if bit_shift && dl >= 2 { dl } else { 0 };
      divisor + exact_divide_need(qn, dl, t)
    }

    /// At least the limbs that `exact_quotient_in` uses for any two values of a storage of `n`
    /// limbs: the shifted divisor, at most half the storage, below the threshold of the division
    /// by halves, and twice the storage from it. A closed form; it saturates.
    const fn exact_quotient_bound(n: usize, t: Thresholds) -> usize {
      if n < t.hensel_halves {
        n.div_ceil(2)
      } else {
        n.saturating_mul(2)
      }
    }

    /// The arrays of the storage that `exact_quotient` declares: one, and two from the threshold of
    /// the division by halves, which hold `exact_quotient_bound`.
    const fn exact_quotient_arrays(n: usize) -> usize {
      if n < THRESHOLDS.hensel_halves { 1 } else { 2 }
    }

    /// The quotient of `lhs / rhs` when `rhs` divides `lhs`, by Hensel's division in the array
    /// that it returns, which holds the low `qn` limbs of `lhs` shifted right by `shift`, the
    /// trailing zeros of `rhs`, and becomes the quotient limb by limb. `dl` is the count of the
    /// shifted divisor's limbs that the division reads, and `work` holds at least
    /// `exact_quotient_need` limbs.
    const fn exact_quotient_in<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      shift: u32,
      qn: usize,
      dl: usize,
      work: &mut [Limb],
      t: Thresholds,
    ) -> [Limb; N] {
      let (at, bits) = ((shift / Limb::BITS) as usize, shift % Limb::BITS);
      debug_assert!(
        work.len() >= exact_quotient_need(qn, dl, bits != 0, t),
        "the working space is short"
      );
      let mut quotient = [0; N];
      shift_right_into(quotient.split_at_mut(qn).0, lhs, at, bits);
      if dl == 1 {
        // A divisor of one limb is a scalar, which no region holds.
        let mut divisor: [Limb; 1] = [0];
        shift_right_into(&mut divisor, rhs, at, bits);
        let inverse = inverse_of_odd_limb(divisor[0]);
        exact_divide_halves(quotient.split_at_mut(qn).0, &divisor, inverse, work, t);
      } else if bits == 0 {
        // A shift of whole limbs needs no copy: the divisor's limbs are read where they are.
        let divisor = part(rhs, at, dl);
        let inverse = inverse_of_odd_limb(divisor[0]);
        exact_divide_halves(quotient.split_at_mut(qn).0, divisor, inverse, work, t);
      } else {
        let (divisor, scratch) = work.split_at_mut(dl);
        shift_right_into(divisor, rhs, at, bits);
        let inverse = inverse_of_odd_limb(divisor[0]);
        exact_divide_halves(quotient.split_at_mut(qn).0, divisor, inverse, scratch, t);
      }
      quotient
    }

    /// `exact_quotient_in` with `K` arrays of the storage as its working space, or, in a storage
    /// whose arrays hold more than the local buffer, with that buffer when `need` fits.
    /// `exact_quotient` checks that `K` arrays hold every need of the width.
    const fn exact_quotient_on<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      shift: u32,
      qn: usize,
      dl: usize,
      need: usize,
    ) -> [Limb; N] {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } && need <= LOCAL_LIMBS {
        let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
        let (work, _) = local.split_at_mut(need);
        return exact_quotient_in(lhs, rhs, shift, qn, dl, work, THRESHOLDS);
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      exact_quotient_in(lhs, rhs, shift, qn, dl, work.as_flattened_mut(), THRESHOLDS)
    }

    /// The quotient of `lhs / rhs` when `rhs` divides `lhs`, by Hensel's division: from the lowest
    /// limb up, each quotient limb is the one that clears the lowest limb of what remains, so
    /// nothing is estimated, normalized or corrected, and no remainder is computed. At one limb it
    /// is the limb's own division. For a pair that `rhs` does not divide, some value of `N` limbs;
    /// for a zero `rhs`, zero. The quotient is computed in place in the array that it returns, and
    /// from 180 limbs (90 for limbs of 128 bits) by halves.
    pub(crate) const fn exact_quotient<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
    ) -> [Limb; N] {
      // Both operands lose the divisor's trailing zeros, which leaves an exact quotient as it is
      // and makes the divisor odd, so that its lowest limb has an inverse modulo `2^B`.
      let shift = match lowest_one(rhs) {
        Some(shift) => shift,
        None => return [0; N],
      };
      // One limb takes the limb's own division, which costs less than the chain of dependent
      // products of the divisor's inverse. The divisor is not zero here, and for a pair that it
      // does not divide the division gives the truncated quotient.
      if N == 1 {
        let mut quotient = [0; N];
        quotient[0] = lhs[0] / rhs[0];
        return quotient;
      }
      let (nn, dn) = (shifted_limbs(lhs, shift), shifted_limbs(rhs, shift));
      // The divisor keeps its lowest one, so it has at least one significant limb. A dividend with
      // fewer of them is below the divisor: it is zero when the division is exact, as the quotient
      // is.
      if nn < dn {
        return [0; N];
      }
      // Quotient limb `i` depends on the limbs up to `i` of the dividend and of the divisor alone.
      let qn = nn - dn + 1;
      let dl = smaller(dn, qn);
      let need = exact_quotient_need(qn, dl, shift % Limb::BITS != 0, THRESHOLDS);
      // A quotient below the threshold of the division by halves takes no working space when its
      // divisor is read where it is: shifted by whole limbs, or of one limb.
      if need == 0 {
        let mut none: [Limb; 0] = [];
        return exact_quotient_in(lhs, rhs, shift, qn, dl, &mut none, THRESHOLDS);
      }
      // The one check of the working space, as in `div_rem`. The `2` and the `1` of the calls are
      // `exact_quotient_arrays(N)`.
      const {
        assert!(exact_quotient_bound(N, THRESHOLDS) <= exact_quotient_arrays(N).saturating_mul(N))
      };
      if const { exact_quotient_arrays(N) == 2 } {
        exact_quotient_on::<N, 2>(lhs, rhs, shift, qn, dl, need)
      } else {
        exact_quotient_on::<N, 1>(lhs, rhs, shift, qn, dl, need)
      }
    }

    /// The quotient of `lhs / rhs` when `rhs` divides `lhs`, as [`exact_quotient`] gives it,
    /// wrapped to `bits` bits: for any other pair, a value of `bits` bits. Requires `bits <= B * N`
    /// and both values below `2^bits`.
    #[inline]
    pub(crate) const fn exact_quotient_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> [Limb; N] {
      // An exact quotient is at most `lhs`, which is below `2^bits`, so the mask changes only the
      // value of a pair that `rhs` does not divide.
      zero_extend(&exact_quotient(lhs, rhs), bits)
    }

    /// Copies the limbs of `product` below `N`, up to its top nonzero one, into `value`, and
    /// returns how many it copied and whether a limb of `product` from `N` up is nonzero. Requires
    /// `value` to hold the copied limbs.
    const fn keep_low<const N: usize>(product: &[Limb], value: &mut [Limb]) -> (usize, bool) {
      let mut overflow = false;
      let mut i = N;
      while i < product.len() {
        overflow |= product[i] != 0;
        i += 1;
      }
      let mut top = smaller(product.len(), N);
      while top > 0 && product[top - 1] == 0 {
        top -= 1;
      }
      i = 0;
      while i < top {
        value[i] = product[i];
        i += 1;
      }
      (top, overflow)
    }

    /// The limbs needed to hold any intermediate power of a base of `length` significant limbs to
    /// `exp` within a storage of `n` limbs, widened before multiplying so a 16-bit `usize` never
    /// truncates `exp`.
    const fn pow_limbs(length: usize, exp: u32, n: usize) -> usize {
      let limbs = (length as u64).saturating_mul(exp as u64);
      if limbs >= n as u64 { n } else { limbs as usize }
    }

    /// At least the limbs of working space that `overflowing_pow_in` uses for a base of `length`
    /// significant limbs to the power `exp` in a storage of `n` limbs: the base and the power, of
    /// `l` limbs each, a product of `2 * l`, and the scratch of the products and squares of the
    /// run. The lengths of the run depend on its values, so the scratch is `product_bound` of `l`:
    /// this need holds at `THRESHOLDS`, and at thresholds under which every product of up to `n`
    /// limbs takes the basecase, where it is `4 * l`.
    const fn overflowing_pow_need(length: usize, exp: u32, n: usize, t: Thresholds) -> usize {
      let l = pow_limbs(length, exp, n);
      l.saturating_mul(4).saturating_add(product_bound(l, t))
    }

    /// At least the limbs that `overflowing_pow_in` uses for any base and exponent in a storage of
    /// `n` limbs: its need at `l = n`, four arrays below the threshold of the products' scratch,
    /// and seven from it.
    const fn overflowing_pow_bound(n: usize, t: Thresholds) -> usize {
      n.saturating_mul(4).saturating_add(product_bound(n, t))
    }

    /// The arrays of the storage that `overflowing_pow`'s fast form uses as its working space for a
    /// storage of `n` limbs: the base, the power and a product of two arrays, and from the
    /// threshold of the products' scratch three more.
    const fn overflowing_pow_fast_arrays(n: usize) -> usize {
      if n < smaller(THRESHOLDS.karatsuba, THRESHOLDS.square_karatsuba) {
        4
      } else {
        7
      }
    }

    /// The arrays of the storage that `overflowing_pow` declares: seven from the threshold of the
    /// products' scratch when seven arrays fit `TABLE_BUDGET`, and four otherwise (using plain
    /// basecase products without scratch when seven would exceed `TABLE_BUDGET`).
    const fn overflowing_pow_arrays(n: usize) -> usize {
      let fast = overflowing_pow_fast_arrays(n);
      if fast == 7 && fast.saturating_mul(n).saturating_mul(LIMB_BYTES) > $crate::TABLE_BUDGET {
        4
      } else {
        fast
      }
    }

    /// Thresholds for `overflowing_pow` on a storage of `n` limbs: `THRESHOLDS` when the fast
    /// form fits `TABLE_BUDGET`, and `PLAIN` when it falls back to four arrays.
    const fn overflowing_pow_thresholds(n: usize) -> Thresholds {
      if overflowing_pow_arrays(n) < overflowing_pow_fast_arrays(n) {
        PLAIN
      } else {
        THRESHOLDS
      }
    }

    /// `base^exp` modulo `2^(B * N)`, and whether it is `2^(B * N)` or more, computed in `work`,
    /// which holds at least `overflowing_pow_need(length, exp, N, t)` limbs. Requires `exp >= 2`
    /// and a base of `length` significant limbs, above one. Square-and-multiply from the lowest bit
    /// of `exp`, as before: every square is a factor of the power, so an overflowing square
    /// overflows the power, and the flag is exact.
    const fn overflowing_pow_in<const N: usize>(
      base: &[Limb; N],
      length: usize,
      mut exp: u32,
      work: &mut [Limb],
      t: Thresholds,
    ) -> ([Limb; N], bool) {
      debug_assert!(
        work.len() >= overflowing_pow_need(length, exp, N, t),
        "the working space is short"
      );
      let l = pow_limbs(length, exp, N);
      let (bases, rest) = work.split_at_mut(l);
      let (powers, rest) = rest.split_at_mut(l);
      let (product, scratch) = rest.split_at_mut(2 * l);
      let mut i = 0;
      while i < length {
        bases[i] = base[i];
        i += 1;
      }
      powers[0] = 1;
      let (mut lb, mut lp) = (length, 1);
      let mut overflow = false;
      loop {
        if exp & 1 == 1 {
          debug_assert!(
            scratch.len() >= multiply_need(lp, lb, t),
            "the working space is short"
          );
          let (into, _) = product.split_at_mut(lp + lb);
          multiply(
            into,
            powers.split_at(lp).0,
            bases.split_at(lb).0,
            scratch,
            t,
          );
          let (kept, carried) = keep_low::<N>(product.split_at(lp + lb).0, powers);
          lp = kept;
          overflow |= carried;
          // A nonzero power reaches zero only past `2^(B * N)`, and every later product keeps it
          // there.
          if lp == 0 {
            debug_assert!(overflow, "the power wrapped to zero");
            return ([0; N], true);
          }
          if exp == 1 {
            let mut power = [0; N];
            i = 0;
            while i < lp {
              power[i] = powers[i];
              i += 1;
            }
            return (power, overflow);
          }
        }
        exp >>= 1;
        debug_assert!(
          scratch.len() >= square_need(lb, t),
          "the working space is short"
        );
        let (into, _) = product.split_at_mut(2 * lb);
        square(into, bases.split_at(lb).0, scratch, t);
        let (kept, carried) = keep_low::<N>(product.split_at(2 * lb).0, bases);
        lb = kept;
        overflow |= carried;
        // A base that wraps to zero makes the power zero: the exponent's top bit multiplies it in.
        if lb == 0 {
          debug_assert!(overflow, "the base wrapped to zero");
          return ([0; N], true);
        }
      }
    }

    /// `overflowing_pow_in` with `K` arrays of the storage as its working space, or, in a storage
    /// whose arrays hold more than the local buffer, with that buffer for a base and an exponent
    /// whose need it holds. `overflowing_pow` checks that `K` arrays hold every need of the width.
    const fn overflowing_pow_on<const N: usize, const K: usize>(
      base: &[Limb; N],
      length: usize,
      exp: u32,
      t: Thresholds,
    ) -> ([Limb; N], bool) {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } {
        let need = overflowing_pow_need(length, exp, N, t);
        if need <= LOCAL_LIMBS {
          let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
          let (work, _) = local.split_at_mut(need);
          return overflowing_pow_in(base, length, exp, work, t);
        }
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      overflowing_pow_in(base, length, exp, work.as_flattened_mut(), t)
    }

    /// `base^exp` modulo `2^(B * N)`, and whether it is `2^(B * N)` or more. Requires `N >= 1`.
    ///
    /// One limb is the limb's own power, and a power of zero or one, or to the exponent one, is
    /// the base itself. Every other power squares and multiplies in working space that this
    /// function declares: four arrays of the storage, or seven from the threshold of the products'
    /// scratch when that fits `TABLE_BUDGET`, or a local buffer for a short base and exponent of a
    /// wide storage.
    pub(crate) const fn overflowing_pow<const N: usize>(
      base: &[Limb; N],
      exp: u32,
    ) -> ([Limb; N], bool) {
      if exp == 0 {
        return (one(), false);
      }
      if N == 1 {
        let (power, overflow) = base[0].overflowing_pow(exp);
        let mut value = [0; N];
        value[0] = power;
        return (value, overflow);
      }
      let length = significant_limbs(base);
      if exp == 1 || length == 0 || (length == 1 && base[0] == 1) {
        return (*base, false);
      }
      // The one check of the working space, as in `widening_mul`. The `7` and the `4` of the calls
      // are `overflowing_pow_arrays(N)`.
      const {
        assert!(
          overflowing_pow_bound(N, overflowing_pow_thresholds(N))
            <= overflowing_pow_arrays(N).saturating_mul(N)
        )
      };
      let t = const { overflowing_pow_thresholds(N) };
      if const { overflowing_pow_arrays(N) == 7 } {
        overflowing_pow_on::<N, 7>(base, length, exp, t)
      } else {
        overflowing_pow_on::<N, 4>(base, length, exp, t)
      }
    }

    /// `base^exp` modulo `2^(B * N)`, and whether it is `2^(B * N)` or more, placing working space
    /// according to `place`. Requires `N >= 1`.
    pub(crate) fn overflowing_pow_at<const N: usize>(
      base: &[Limb; N],
      exp: u32,
      place: Work,
    ) -> ([Limb; N], bool) {
      if exp == 0 {
        return (one(), false);
      }
      if N == 1 {
        let (power, overflow) = base[0].overflowing_pow(exp);
        let mut value = [0; N];
        value[0] = power;
        return (value, overflow);
      }
      let length = significant_limbs(base);
      if exp == 1 || length == 0 || (length == 1 && base[0] == 1) {
        return (*base, false);
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { spills(overflowing_pow_fast_arrays(N), N) } {
        const {
          assert!(
            overflowing_pow_bound(N, THRESHOLDS)
              <= overflowing_pow_fast_arrays(N).saturating_mul(N)
          )
        };
        let need = overflowing_pow_need(length, exp, N, THRESHOLDS);
        return with_work(need, |work| {
          overflowing_pow_in(base, length, exp, work, THRESHOLDS)
        });
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      overflowing_pow(base, exp)
    }

    /// `base^exp` modulo `2^bits`, and whether it is `2^bits` or more. Requires `bits <= B * N`
    /// and `base < 2^bits`.
    pub(crate) const fn overflowing_pow_bits<const N: usize>(
      base: &[Limb; N],
      exp: u32,
      bits: u32,
    ) -> ([Limb; N], bool) {
      // No limbs hold zero bits, where `base^0 = 1` overflows.
      if N == 0 {
        return ([0; N], exp == 0);
      }
      // The full width holds one, so the power wraps to the width at the end, as for the native
      // integers.
      let (raw, overflow) = overflowing_pow(base, exp);
      (zero_extend(&raw, bits), overflow || !fits_bits(&raw, bits))
    }

    /// `base^exp` modulo `2^bits`, and whether it is `2^bits` or more, placing working space
    /// according to `place`. Requires `bits <= B * N` and `base < 2^bits`.
    pub(crate) fn overflowing_pow_bits_at<const N: usize>(
      base: &[Limb; N],
      exp: u32,
      bits: u32,
      place: Work,
    ) -> ([Limb; N], bool) {
      if N == 0 {
        return ([0; N], exp == 0);
      }
      let (raw, overflow) = overflowing_pow_at(base, exp, place);
      (zero_extend(&raw, bits), overflow || !fits_bits(&raw, bits))
    }

    /// The square root of `value`, rounded down.
    pub(crate) const fn isqrt<const N: usize>(value: &[Limb; N]) -> [Limb; N] {
      let log2 = match checked_ilog2(value) {
        Some(log2) => log2,
        None => return [0; N],
      };
      if log2 < Limb::BITS {
        let mut root = [0; N];
        root[0] = value[0].isqrt();
        return root;
      }
      // Newton's method from above the root: `(2^(log2 / 2 + 1))^2 >= 2^(log2 + 1) > value`. Each
      // step `x - ceil((x - q) / 2)`, which is `floor((x + q) / 2)` for `q = floor(value / x)`,
      // leaves `x` at or above the root and decreases it while it is above, so the first `x` with
      // `q >= x` is the root.
      let mut x = pow2::<N>(log2 / 2 + 1);
      loop {
        let quotient = div_rem(value, &x).0;
        if le(&x, &quotient) {
          return x;
        }
        let gap = overflowing_sub(&overflowing_sub(&x, &quotient).0, &one()).0;
        x = overflowing_sub(&overflowing_sub(&x, &shr(&gap, 1)).0, &one()).0;
      }
    }

    /// The square root of `value`, rounded down, which every unsigned value has.
    #[inline]
    pub(crate) const fn checked_isqrt<const N: usize>(value: &[Limb; N]) -> Option<[Limb; N]> {
      Some(isqrt(value))
    }

    /// The `n`th root of `value`, rounded down. Requires `n >= 1`.
    pub(crate) const fn nth_root<const N: usize>(value: &[Limb; N], n: u32) -> [Limb; N] {
      let log2 = match checked_ilog2(value) {
        Some(log2) => log2,
        None => return [0; N],
      };
      if n == 1 {
        return *value;
      }
      // `value < 2^(log2 + 1) <= 2^n`.
      if n > log2 {
        return one();
      }
      // `n <= log2 < B * N`.
      let degree = from_u32::<N>(n);
      // Newton's method from above the root, as in `isqrt`: `x0^n >= 2^(log2 + 1) > value`, and
      // each step is `floor(((n - 1) * x + q) / n)`, written as `x - (x - q - 1) / n - 1`.
      let mut x = pow2::<N>(log2 / n + 1);
      loop {
        // `value / x^(n - 1)`, which is zero when the power has more bits than `value`. With
        // `2 <= n <= log2`, `x <= 2^log2 < 2^(log2 + 1)`, the width that the power takes.
        let (power, overflow) = overflowing_pow_bits(&x, n - 1, log2 + 1);
        let quotient = if overflow {
          [0; N]
        } else {
          div_rem(value, &power).0
        };
        if le(&x, &quotient) {
          return x;
        }
        let gap = overflowing_sub(&overflowing_sub(&x, &quotient).0, &one()).0;
        x = overflowing_sub(&overflowing_sub(&x, &div_rem(&gap, &degree).0).0, &one()).0;
      }
    }

    /// The `n`th root of `value`, rounded down, or `None` if `n` is zero.
    pub(crate) const fn checked_nth_root<const N: usize>(
      value: &[Limb; N],
      n: u32,
    ) -> Option<[Limb; N]> {
      if n == 0 {
        None
      } else {
        Some(nth_root(value, n))
      }
    }

    /// The smallest power of two at least `value`, wrapped to `bits` bits, and whether it is
    /// `2^bits` or more, as it is at zero bits, where the power of two of zero is one. Requires
    /// `bits <= B * N` and `value < 2^bits`.
    pub(crate) const fn next_power_of_two_bits<const N: usize>(
      value: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], bool) {
      let exp = match checked_ilog2(value) {
        // `2^log2 <= value < 2^(log2 + 1)`.
        Some(log2) if eq(value, &pow2(log2)) => log2,
        Some(log2) => log2 + 1,
        None => 0,
      };
      // `2^exp` wraps to zero at `bits <= exp`.
      if exp < bits {
        (pow2(exp), false)
      } else {
        ([0; N], true)
      }
    }

    /// `-x` modulo `2^(B * x.len())`, in place: the complement plus one.
    const fn negate(x: &mut [Limb]) {
      let mut carry = true;
      let mut i = 0;
      while i < x.len() {
        let (limb, overflow) = (!x[i]).overflowing_add(carry as Limb);
        x[i] = limb;
        carry = overflow;
        i += 1;
      }
    }

    /// The limb at `index` of the limbs of `t` and the bit `over` above them, or zero above both.
    const fn limb_at(t: &[Limb], over: bool, index: usize) -> Limb {
      if index < t.len() {
        t[index]
      } else if index == t.len() {
        over as Limb
      } else {
        0
      }
    }

    /// Returns `true` if `inv` belongs to `modulus` at the width `bits`: if the lowest
    /// `min(64, bits)` bits of `modulus * inv` are all ones, as they are for `inv = -modulus^-1`
    /// modulo `2^64`. No `inv` belongs to an even modulus. Requires `bits >= 1`.
    const fn montgomery_inverse_matches<const N: usize>(
      modulus: &[Limb; N],
      inv: u64,
      bits: u32,
    ) -> bool {
      let ones = if bits >= 64 {
        u64::MAX
      } else {
        u64::MAX >> (64 - bits)
      };
      (word(modulus, 0).wrapping_mul(inv) & ones) == ones
    }

    /// The limb by which the steps of the reduction multiply: `inv`, which the check has found to
    /// be `-modulus^-1` modulo `2^min(64, bits)`, modulo `2^B`; for a limb of 128 bits it is
    /// lifted by a step of Newton's iteration, `y * (2 + m0 * y)`, which doubles the bits that are
    /// right. Products alone: a constant shift of 64 bits would not compile in the narrow limb
    /// modules.
    const fn montgomery_limb_inverse(m0: Limb, inv: u64) -> Limb {
      let y = inv as Limb;
      if Limb::BITS > 64 {
        y.wrapping_mul(Limb::wrapping_add(2, m0.wrapping_mul(y)))
      } else {
        y
      }
    }

    /// `lhs * rhs / 2^bits` modulo `modulus`, Montgomery's product at the width `bits`, into `out`,
    /// by CIOS: for each limb of `rhs` below `bits / B`, the product by that limb and the multiple
    /// of `modulus` that clears the lowest limb are added in one pass, and the cleared limb is
    /// dropped; a last step of `bits % B` bits clears those bits and shifts them out; one
    /// subtraction ends it. `lhs`, `modulus` and `out` have one length, which holds both values,
    /// and `rhs` holds `ceil(bits / B)` limbs and is below `2^bits`. Requires `inv` to be
    /// `-modulus^-1` modulo `2^B`, and `bits >= 1`. The result is below `modulus` when `lhs` is,
    /// and below `lhs` otherwise.
    const fn montgomery_cios(
      out: &mut [Limb],
      lhs: &[Limb],
      rhs: &[Limb],
      modulus: &[Limb],
      inv: Limb,
      bits: u32,
    ) {
      let len = out.len();
      let mut k = 0;
      while k < len {
        out[k] = 0;
        k += 1;
      }
      // `out` and the bit `over` above its limbs hold the sum, which stays below `lhs + modulus`
      // after every step, whatever `rhs` is.
      let full = (bits / Limb::BITS) as usize;
      let rest = bits % Limb::BITS;
      let mut over = false;
      let mut i = 0;
      while i < full {
        let d = rhs[i];
        let (low, mut c1) = $carrying_mul_add(lhs[0], d, 0, out[0]);
        let q = low.wrapping_mul(inv);
        let (cleared, mut c2) = $carrying_mul_add(modulus[0], q, 0, low);
        debug_assert!(cleared == 0, "the step clears the lowest limb");
        let mut j = 1;
        while j < len {
          let (sum, carry) = $carrying_mul_add(lhs[j], d, c1, out[j]);
          c1 = carry;
          let (sum, carry) = $carrying_mul_add(modulus[j], q, c2, sum);
          c2 = carry;
          out[j - 1] = sum;
          j += 1;
        }
        let (top, first) = c1.overflowing_add(c2);
        let (top, second) = top.overflowing_add(over as Limb);
        out[len - 1] = top;
        over = first || second;
        i += 1;
      }
      if rest > 0 {
        // The last limb of `rhs` and `q` are below `2^rest`, and so are the carries: the sum fits
        // the limbs of `out` and a limb `top` above them, and drops its low `rest` bits, which are
        // zero.
        let d = rhs[full];
        let mask: Limb = (1 << rest) - 1;
        let (low, mut c1) = $carrying_mul_add(lhs[0], d, 0, out[0]);
        let q = low.wrapping_mul(inv) & mask;
        let (mut previous, mut c2) = $carrying_mul_add(modulus[0], q, 0, low);
        debug_assert!((previous & mask) == 0, "the last step clears the low bits");
        let mut j = 1;
        while j < len {
          let (sum, carry) = $carrying_mul_add(lhs[j], d, c1, out[j]);
          c1 = carry;
          let (sum, carry) = $carrying_mul_add(modulus[j], q, c2, sum);
          c2 = carry;
          out[j - 1] = previous >> rest | sum << (Limb::BITS - rest);
          previous = sum;
          j += 1;
        }
        let top = c1 + c2 + over as Limb;
        out[len - 1] = previous >> rest | top << (Limb::BITS - rest);
        over = top >> rest != 0;
      }
      // Below `lhs + modulus`: one subtraction brings it below `modulus` when `lhs` is, and below
      // `lhs` otherwise.
      if over || !is_below(out, 0, modulus) {
        let borrow = sub_assign(out, modulus);
        debug_assert!(borrow == over, "the subtraction borrows the bit above the limbs");
      }
    }

    /// The rows of Montgomery's reduction of the value of `t` at the width `bits`: for each limb
    /// below `bits / B` the multiple of `modulus` that clears it, and for the last `bits % B` bits
    /// the multiple that clears them, each added at its limb and carried up through `t`. Returns
    /// whether a carry left the top limb of `t`, which happens at most once. Requires `inv` to be
    /// `-modulus^-1` modulo `2^B`, and the rows within `t`: `ceil(bits / B) + modulus.len()` at
    /// most `t.len()`.
    const fn montgomery_rows(t: &mut [Limb], modulus: &[Limb], inv: Limb, bits: u32) -> bool {
      let full = (bits / Limb::BITS) as usize;
      let rest = bits % Limb::BITS;
      let mut over = false;
      let mut i = 0;
      while i < full {
        let q = t[i].wrapping_mul(inv);
        let carry = mul_limb_add(part_mut(t, i, modulus.len()), modulus, q);
        debug_assert!(t[i] == 0, "the row clears its limb");
        // The row ends below the top limb of `t`, so the carry has a limb to go into.
        over |= increment(t.split_at_mut(i + modulus.len()).1, carry);
        i += 1;
      }
      if rest > 0 {
        let mask: Limb = (1 << rest) - 1;
        let q = t[full].wrapping_mul(inv) & mask;
        let carry = mul_limb_add(part_mut(t, full, modulus.len()), modulus, q);
        debug_assert!((t[full] & mask) == 0, "the last row clears its bits");
        over |= increment(t.split_at_mut(full + modulus.len()).1, carry);
      }
      over
    }

    /// The value of the limbs of `t` and the bit `over` above them, shifted right by `bits`, into
    /// `out`, less `modulus` if it is not below it: the end of Montgomery's reduction, whose
    /// shifted value is below twice the larger of the operand and the modulus. `out` and `modulus`
    /// have one length, which holds that value but its top bit.
    const fn montgomery_finish(
      out: &mut [Limb],
      t: &[Limb],
      over: bool,
      modulus: &[Limb],
      bits: u32,
    ) {
      let whole = (bits / Limb::BITS) as usize;
      let shift = bits % Limb::BITS;
      // The limbs of the shifted value, and above them its top bit.
      let mut top: Limb = 0;
      let mut j = 0;
      while j <= out.len() {
        let mut limb = limb_at(t, over, whole + j) >> shift;
        // A shift of zero takes no bits from the limb above: the shift by `B` would overflow.
        if shift > 0 {
          limb |= limb_at(t, over, whole + j + 1) << (Limb::BITS - shift);
        }
        if j < out.len() {
          out[j] = limb;
        } else {
          top = limb;
        }
        j += 1;
      }
      debug_assert!(top <= 1, "the shifted value is below twice the limbs");
      if top != 0 || !is_below(out, 0, modulus) {
        let borrow = sub_assign(out, modulus);
        debug_assert!(borrow == (top != 0), "the subtraction borrows the top bit");
      }
    }

    /// The inverse of the odd `value` modulo `2^(B * x.len())`, into `x`, by Newton's iteration
    /// `x = x * (2 - value * x)` on growing prefixes: from the inverse of the lowest limb, each
    /// round doubles the limbs that are right with two low products. `e` has at least the length of
    /// `x`, and `scratch` at least `invert_odd_scratch(x.len(), thresholds)` limbs. Requires
    /// `value[0]` odd and `value.len() >= x.len()`.
    const fn invert_odd(
      x: &mut [Limb],
      value: &[Limb],
      e: &mut [Limb],
      scratch: &mut [Limb],
      thresholds: Thresholds,
    ) {
      let n = x.len();
      if n == 0 {
        return;
      }
      let mut i = 1;
      while i < n {
        x[i] = 0;
        i += 1;
      }
      x[0] = inverse_of_odd_limb(value[0]);
      let mut k = 1;
      while k < n {
        let k2 = if 2 * k < n { 2 * k } else { n };
        // `value * x` modulo `2^(B * k2)`, with the limbs of `x` from `k` zero: one in its low `k`
        // limbs, as `x` is the inverse to `k` limbs, so its limbs from `k` are those of
        // `value * x - 1`.
        {
          let (e, _) = e.split_at_mut(k2);
          let (value, _) = value.split_at(k2);
          let (x, _) = x.split_at(k2);
          low_product(e, value, x, scratch, thresholds);
        }
        debug_assert!(e[0] == 1, "the inverse to `k` limbs");
        // `x - x * (value * x - 1)`: the correction starts at limb `k`, so its low `k2 - k` limbs
        // come from those of `x` and of `e` from `k`, and the limbs of `x` from `k` take their
        // negation.
        let h = k2 - k;
        let (low, high) = x.split_at_mut(k);
        let (high, _) = high.split_at_mut(h);
        let (low, _) = low.split_at(h);
        let (_, correction) = e.split_at(k);
        let (correction, _) = correction.split_at(h);
        low_product(high, low, correction, scratch, thresholds);
        negate(high);
        k = k2;
      }
    }

    /// Exact scratch limbs that `invert_odd` touches for an inverse of `n` limbs: the maximum of
    /// `low_product_need` across the prefix lengths `k2` and correction lengths `k2 - k` that its
    /// doubling rounds visit.
    const fn invert_odd_scratch(n: usize, t: Thresholds) -> usize {
      let mut need = 0;
      let mut k = 1;
      while k < n {
        let k2 = if 2 * k < n { 2 * k } else { n };
        need = larger(need, low_product_need(k2, t));
        need = larger(need, low_product_need(k2 - k, t));
        k = k2;
      }
      need
    }

    /// Exact limbs of working space that `inv_ring_in` uses for a width occupying `len` limbs:
    /// none up to one limb, and `len` limbs for the error term plus `invert_odd_scratch(len, t)`
    /// above one limb.
    const fn inv_ring_need(len: usize, t: Thresholds) -> usize {
      if len <= 1 {
        0
      } else {
        len + invert_odd_scratch(len, t)
      }
    }

    /// Closed-form bound on `inv_ring_need` for any width in a storage of `n` limbs: zero up to
    /// one limb, one array below `t.low_product`, and five arrays from `t.low_product` (where
    /// Mulders' low product uses at most four arrays of scratch). Saturates on overflow.
    const fn inv_ring_bound(n: usize, t: Thresholds) -> usize {
      if n <= 1 {
        0
      } else if n < t.low_product {
        n
      } else {
        n.saturating_mul(5)
      }
    }

    /// Working arrays of `inv_ring`'s fast form for a storage of `n` limbs.
    const fn inv_ring_fast_arrays(n: usize) -> usize {
      if n <= 1 {
        0
      } else if n < THRESHOLDS.low_product {
        1
      } else {
        5
      }
    }

    /// Working arrays declared by `inv_ring_bits`: five from `THRESHOLDS.low_product` when five
    /// arrays fit `TABLE_BUDGET`, falling back to one array (schoolbook low products) when five
    /// would exceed `TABLE_BUDGET`.
    const fn inv_ring_arrays(n: usize) -> usize {
      let fast = inv_ring_fast_arrays(n);
      if fast == 5 && fast.saturating_mul(n).saturating_mul(LIMB_BYTES) > $crate::TABLE_BUDGET {
        1
      } else {
        fast
      }
    }

    /// Thresholds for `inv_ring_bits` on a storage of `n` limbs: `THRESHOLDS` when the fast form
    /// fits `TABLE_BUDGET`, and `PLAIN` when it falls back to one array.
    const fn inv_ring_thresholds(n: usize) -> Thresholds {
      if inv_ring_arrays(n) < inv_ring_fast_arrays(n) {
        PLAIN
      } else {
        THRESHOLDS
      }
    }

    /// The inverse of the odd `value` modulo `2^bits`, computed in the array that it returns and
    /// `work`, which holds at least `inv_ring_need(ceil(bits / B), t)` limbs. Requires `bits > B`
    /// and `value` odd.
    const fn inv_ring_in<const N: usize>(
      value: &[Limb; N],
      bits: u32,
      work: &mut [Limb],
      t: Thresholds,
    ) -> [Limb; N] {
      let len = bits.div_ceil(Limb::BITS) as usize;
      debug_assert!(
        len > 1 && work.len() >= inv_ring_need(len, t),
        "the working space is short"
      );
      let mut inverse = [0; N];
      let (e, scratch) = work.split_at_mut(len);
      invert_odd(inverse.split_at_mut(len).0, value, e, scratch, t);
      zero_extend(&inverse, bits)
    }

    /// `inv_ring_in` with `K` arrays of the storage as its working space, or with the local buffer
    /// when `K * N > LOCAL_LIMBS` and the width's need fits in `LOCAL_LIMBS`.
    const fn inv_ring_on<const N: usize, const K: usize>(
      value: &[Limb; N],
      bits: u32,
      t: Thresholds,
    ) -> [Limb; N] {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } {
        let len = bits.div_ceil(Limb::BITS) as usize;
        let need = inv_ring_need(len, t);
        if need <= LOCAL_LIMBS {
          let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
          let (work, _) = local.split_at_mut(need);
          return inv_ring_in(value, bits, work, t);
        }
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      inv_ring_in(value, bits, work.as_flattened_mut(), t)
    }

    /// The inverse of `value` modulo `2^bits`: the value whose product with `value`, modulo
    /// `2^bits`, is one, or `None` for an even value. At zero bits, where one is zero, zero.
    /// Requires `bits <= B * N` and `value < 2^bits`.
    pub(crate) const fn inv_ring_bits<const N: usize>(
      value: &[Limb; N],
      bits: u32,
    ) -> Option<[Limb; N]> {
      if bits == 0 {
        return Some([0; N]);
      }
      let [low, ..] = value as &[Limb] else {
        return None;
      };
      // An even value has no inverse modulo a power of two.
      if *low & 1 == 0 {
        return None;
      }
      let len = bits.div_ceil(Limb::BITS) as usize;
      if len == 1 {
        let mut inverse = [0; N];
        if let [first, ..] = &mut inverse as &mut [Limb] {
          *first = inverse_of_odd_limb(*low);
        }
        return Some(zero_extend(&inverse, bits));
      }
      const {
        assert!(
          inv_ring_bound(N, inv_ring_thresholds(N)) <= inv_ring_arrays(N).saturating_mul(N)
        )
      };
      let t = const { inv_ring_thresholds(N) };
      Some(if const { inv_ring_arrays(N) == 5 } {
        inv_ring_on::<N, 5>(value, bits, t)
      } else {
        inv_ring_on::<N, 1>(value, bits, t)
      })
    }

    /// The inverse of `value` modulo `2^bits`, placing working space according to `place`.
    /// Requires `bits <= B * N` and `value < 2^bits`.
    pub(crate) fn inv_ring_bits_at<const N: usize>(
      value: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> Option<[Limb; N]> {
      if bits == 0 {
        return Some([0; N]);
      }
      let [low, ..] = value as &[Limb] else {
        return None;
      };
      if *low & 1 == 0 {
        return None;
      }
      let len = bits.div_ceil(Limb::BITS) as usize;
      if len == 1 {
        let mut inverse = [0; N];
        if let [first, ..] = &mut inverse as &mut [Limb] {
          *first = inverse_of_odd_limb(*low);
        }
        return Some(zero_extend(&inverse, bits));
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { spills(inv_ring_fast_arrays(N), N) } {
        const {
          assert!(inv_ring_bound(N, THRESHOLDS) <= inv_ring_fast_arrays(N).saturating_mul(N))
        };
        let need = inv_ring_need(len, THRESHOLDS);
        return Some(with_work(need, |work| {
          inv_ring_in(value, bits, work, THRESHOLDS)
        }));
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      inv_ring_bits(value, bits)
    }

    /// `lhs * rhs / 2^bits` modulo `modulus` by CIOS over the significant limbs of `lhs` and
    /// `modulus`, in one array. Requires `inv` checked and lifted, and `bits >= 1`.
    const fn mul_redc_cios<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      inv: Limb,
      bits: u32,
    ) -> [Limb; N] {
      let (a, m) = (significant_limbs(lhs), significant_limbs(modulus));
      // The sum stays below `lhs + modulus`, which these limbs and one bit hold: `rhs` adds steps,
      // not limbs. The modulus is odd, so there is one.
      let len = larger(a, m);
      let mut product = [0; N];
      let (out, _) = product.split_at_mut(len);
      let (lhs, _) = lhs.split_at(len);
      let (modulus, _) = modulus.split_at(len);
      montgomery_cios(out, lhs, rhs, modulus, inv, bits);
      product
    }

    /// `t / 2^bits` modulo `modulus`, for the product `t` of an operand of `a` significant limbs
    /// with another value below `2^bits`, in `buffer`: the rows over the `m` significant limbs of
    /// `modulus`, then the end of the reduction into `max(a, m)` limbs.
    const fn montgomery_reduce_slice<const N: usize>(
      buffer: &mut [Limb],
      modulus: &[Limb; N],
      a: usize,
      m: usize,
      inv: Limb,
      bits: u32,
    ) -> [Limb; N] {
      let over = montgomery_rows(buffer, modulus.split_at(m).0, inv, bits);
      let out_len = larger(a, m);
      let mut result = [0; N];
      montgomery_finish(
        result.split_at_mut(out_len).0,
        buffer,
        over,
        modulus.split_at(out_len).0,
        bits,
      );
      result
    }

    /// Exact limbs of working space that `mul_redc_in` uses for nonzero operands of `a` and `b`
    /// significant limbs and an odd modulus of `m` significant limbs at `bits` bits: the reduction
    /// buffer of `max(a + b, ceil(bits / B) + m)` limbs and the product's scratch.
    const fn mul_redc_need(a: usize, b: usize, m: usize, bits: u32, t: Thresholds) -> usize {
      let w = bits.div_ceil(Limb::BITS) as usize;
      larger(a + b, w + m) + multiply_need(a, b, t)
    }

    /// Closed-form bound on `mul_redc_need` for any operands of a storage of `n` limbs: zero below
    /// `t.karatsuba` (where CIOS runs in the result), and five arrays from `t.karatsuba` (two for
    /// the reduction buffer and at most three for `multiply`). Saturates on overflow.
    const fn mul_redc_bound(n: usize, t: Thresholds) -> usize {
      if n < t.karatsuba {
        0
      } else {
        n.saturating_mul(5)
      }
    }

    /// Working arrays of `mul_redc`'s fast form for a storage of `n` limbs: none below the
    /// Karatsuba threshold, where CIOS runs in the result, and five from it.
    const fn mul_redc_fast_arrays(n: usize) -> usize {
      if n < THRESHOLDS.karatsuba { 0 } else { 5 }
    }

    /// Working arrays declared by `mul_redc_bits`: none below the Karatsuba threshold or when five
    /// arrays exceed `TABLE_BUDGET` (falling back to CIOS), and five otherwise.
    const fn mul_redc_arrays(n: usize) -> usize {
      let fast = mul_redc_fast_arrays(n);
      if fast.saturating_mul(n).saturating_mul(LIMB_BYTES) > $crate::TABLE_BUDGET {
        0
      } else {
        fast
      }
    }

    /// Closed-form limb bound for `mul_redc_bits`: zero when `mul_redc_bits` takes CIOS, and
    /// `mul_redc_bound` otherwise.
    const fn mul_redc_shell_bound(n: usize) -> usize {
      if mul_redc_arrays(n) == 0 {
        0
      } else {
        mul_redc_bound(n, THRESHOLDS)
      }
    }

    /// `lhs * rhs / 2^bits` modulo `modulus` in the separated form, computed in `work`, which
    /// holds at least `mul_redc_need(a, b, m, bits, t)` limbs: the product of the significant
    /// limbs by `multiply`, then `montgomery_reduce_slice`. Requires nonzero operands and `inv`
    /// checked and lifted.
    const fn mul_redc_in<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      inv: Limb,
      bits: u32,
      work: &mut [Limb],
      t: Thresholds,
    ) -> [Limb; N] {
      let (a, b, m) = (
        significant_limbs(lhs),
        significant_limbs(rhs),
        significant_limbs(modulus),
      );
      debug_assert!(
        a > 0 && b > 0 && m > 0 && work.len() >= mul_redc_need(a, b, m, bits, t),
        "the working space is short"
      );
      let w = bits.div_ceil(Limb::BITS) as usize;
      let buf_len = larger(a + b, w + m);
      let (buffer, scratch) = work.split_at_mut(buf_len);
      multiply(
        buffer.split_at_mut(a + b).0,
        lhs.split_at(a).0,
        rhs.split_at(b).0,
        scratch,
        t,
      );
      let mut i = a + b;
      while i < buf_len {
        buffer[i] = 0;
        i += 1;
      }
      montgomery_reduce_slice(buffer, modulus, a, m, inv, bits)
    }

    /// `mul_redc_in` with `K` arrays of the storage as its working space, or with the local buffer
    /// when `K * N > LOCAL_LIMBS` and the operands' need fits in `LOCAL_LIMBS`.
    const fn mul_redc_on<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      inv: Limb,
      bits: u32,
    ) -> [Limb; N] {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } {
        let (a, b, m) = (
          significant_limbs(lhs),
          significant_limbs(rhs),
          significant_limbs(modulus),
        );
        let need = mul_redc_need(a, b, m, bits, THRESHOLDS);
        if need <= LOCAL_LIMBS {
          let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
          let (work, _) = local.split_at_mut(need);
          return mul_redc_in(lhs, rhs, modulus, inv, bits, work, THRESHOLDS);
        }
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      mul_redc_in(lhs, rhs, modulus, inv, bits, work.as_flattened_mut(), THRESHOLDS)
    }

    /// `lhs * rhs / 2^bits` modulo `modulus`, Montgomery's product at the width `bits`, or `None`
    /// if `inv` does not belong to `modulus`: if the lowest `min(64, bits)` bits of `modulus * inv`
    /// are not all ones, as for every even modulus. At zero bits, zero. The result is below
    /// `modulus` when `lhs` is, and below `lhs` otherwise. Requires `bits <= B * N` and the three
    /// values below `2^bits`.
    pub(crate) const fn mul_redc_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      inv: u64,
      bits: u32,
    ) -> Option<[Limb; N]> {
      if bits == 0 {
        return Some([0; N]);
      }
      let [m0, ..] = modulus as &[Limb] else {
        return None;
      };
      if !montgomery_inverse_matches(modulus, inv, bits) {
        return None;
      }
      let (a, b) = (significant_limbs(lhs), significant_limbs(rhs));
      if a == 0 || b == 0 {
        return Some([0; N]);
      }
      let inv = montgomery_limb_inverse(*m0, inv);
      // From the Karatsuba threshold (when five arrays fit `TABLE_BUDGET`) the product of the
      // significant limbs and the rows cost fewer limb products than CIOS, and below it a width
      // declares no reduction buffer.
      const {
        assert!(mul_redc_shell_bound(N) <= mul_redc_arrays(N).saturating_mul(N))
      };
      Some(if const { mul_redc_arrays(N) == 0 } {
        mul_redc_cios(lhs, rhs, modulus, inv, bits)
      } else {
        mul_redc_on::<N, 5>(lhs, rhs, modulus, inv, bits)
      })
    }

    /// `lhs * rhs / 2^bits` modulo `modulus`, placing working space according to `place`. Requires
    /// `bits <= B * N` and the three values below `2^bits`.
    pub(crate) fn mul_redc_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      inv: u64,
      bits: u32,
      place: Work,
    ) -> Option<[Limb; N]> {
      if bits == 0 {
        return Some([0; N]);
      }
      if !montgomery_inverse_matches(modulus, inv, bits) {
        return None;
      }
      let (a, b) = (significant_limbs(lhs), significant_limbs(rhs));
      if a == 0 || b == 0 {
        return Some([0; N]);
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { spills(mul_redc_fast_arrays(N), N) } {
        const {
          assert!(mul_redc_bound(N, THRESHOLDS) <= mul_redc_fast_arrays(N).saturating_mul(N))
        };
        let [m0, ..] = modulus as &[Limb] else {
          return None;
        };
        let inv = montgomery_limb_inverse(*m0, inv);
        let m = significant_limbs(modulus);
        let need = mul_redc_need(a, b, m, bits, THRESHOLDS);
        return Some(with_work(need, |work| {
          mul_redc_in(lhs, rhs, modulus, inv, bits, work, THRESHOLDS)
        }));
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      mul_redc_bits(lhs, rhs, modulus, inv, bits)
    }

    /// Exact limbs of working space that `square_redc_in` uses for a nonzero operand of `a`
    /// significant limbs and an odd modulus of `m` significant limbs at `bits` bits: the reduction
    /// buffer of `max(2 * a, ceil(bits / B) + m)` limbs and the squaring's scratch.
    const fn square_redc_need(a: usize, m: usize, bits: u32, t: Thresholds) -> usize {
      let w = bits.div_ceil(Limb::BITS) as usize;
      larger(2 * a, w + m) + square_need(a, t)
    }

    /// Closed-form bound on `square_redc_need` for any operands of a storage of `n` limbs: zero at
    /// no limbs, two arrays below `t.square_karatsuba`, and five arrays from `t.square_karatsuba`.
    /// Saturates on overflow.
    const fn square_redc_bound(n: usize, t: Thresholds) -> usize {
      if n == 0 {
        0
      } else if n < t.square_karatsuba {
        n.saturating_mul(2)
      } else {
        n.saturating_mul(5)
      }
    }

    /// Working arrays of `square_redc`'s fast form for a storage of `n` limbs: none at no limbs,
    /// two below the squaring Karatsuba threshold, and five from it.
    const fn square_redc_fast_arrays(n: usize) -> usize {
      if n == 0 {
        0
      } else if n < THRESHOLDS.square_karatsuba {
        2
      } else {
        5
      }
    }

    /// Working arrays declared by `square_redc_bits`: five from `THRESHOLDS.square_karatsuba` when
    /// five arrays fit `TABLE_BUDGET`, falling back to two arrays (schoolbook squaring) when five
    /// would exceed `TABLE_BUDGET`.
    const fn square_redc_arrays(n: usize) -> usize {
      let fast = square_redc_fast_arrays(n);
      if fast == 5 && fast.saturating_mul(n).saturating_mul(LIMB_BYTES) > $crate::TABLE_BUDGET {
        2
      } else {
        fast
      }
    }

    /// Thresholds for `square_redc_bits` on a storage of `n` limbs: `THRESHOLDS` when the fast
    /// form fits `TABLE_BUDGET`, and `PLAIN` when it falls back to two arrays.
    const fn square_redc_thresholds(n: usize) -> Thresholds {
      if square_redc_arrays(n) < square_redc_fast_arrays(n) {
        PLAIN
      } else {
        THRESHOLDS
      }
    }

    /// `value * value / 2^bits` modulo `modulus` in the separated form, computed in `work`, which
    /// holds at least `square_redc_need(a, m, bits, t)` limbs: the squaring of the significant
    /// limbs by `square`, which computes each product of two limbs once, then
    /// `montgomery_reduce_slice`. Requires nonzero `value` and `inv` checked and lifted.
    const fn square_redc_in<const N: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
      inv: Limb,
      bits: u32,
      work: &mut [Limb],
      t: Thresholds,
    ) -> [Limb; N] {
      let (a, m) = (significant_limbs(value), significant_limbs(modulus));
      debug_assert!(
        a > 0 && m > 0 && work.len() >= square_redc_need(a, m, bits, t),
        "the working space is short"
      );
      let w = bits.div_ceil(Limb::BITS) as usize;
      let buf_len = larger(2 * a, w + m);
      let (buffer, scratch) = work.split_at_mut(buf_len);
      square(
        buffer.split_at_mut(2 * a).0,
        value.split_at(a).0,
        scratch,
        t,
      );
      let mut i = 2 * a;
      while i < buf_len {
        buffer[i] = 0;
        i += 1;
      }
      montgomery_reduce_slice(buffer, modulus, a, m, inv, bits)
    }

    /// `square_redc_in` with `K` arrays of the storage as its working space, or with the local
    /// buffer when `K * N > LOCAL_LIMBS` and the operands' need fits in `LOCAL_LIMBS`.
    const fn square_redc_on<const N: usize, const K: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
      inv: Limb,
      bits: u32,
      t: Thresholds,
    ) -> [Limb; N] {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } {
        let (a, m) = (significant_limbs(value), significant_limbs(modulus));
        let need = square_redc_need(a, m, bits, t);
        if need <= LOCAL_LIMBS {
          let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
          let (work, _) = local.split_at_mut(need);
          return square_redc_in(value, modulus, inv, bits, work, t);
        }
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      square_redc_in(value, modulus, inv, bits, work.as_flattened_mut(), t)
    }

    /// `value * value / 2^bits` modulo `modulus`, as [`mul_redc_bits`] gives the product of
    /// `value` with itself, or `None` as it does.
    pub(crate) const fn square_redc_bits<const N: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
      inv: u64,
      bits: u32,
    ) -> Option<[Limb; N]> {
      if bits == 0 {
        return Some([0; N]);
      }
      let [m0, ..] = modulus as &[Limb] else {
        return None;
      };
      if !montgomery_inverse_matches(modulus, inv, bits) {
        return None;
      }
      if significant_limbs(value) == 0 {
        return Some([0; N]);
      }
      let inv = montgomery_limb_inverse(*m0, inv);
      const {
        assert!(
          square_redc_bound(N, square_redc_thresholds(N))
            <= square_redc_arrays(N).saturating_mul(N)
        )
      };
      let t = const { square_redc_thresholds(N) };
      Some(if const { square_redc_arrays(N) == 5 } {
        square_redc_on::<N, 5>(value, modulus, inv, bits, t)
      } else {
        square_redc_on::<N, 2>(value, modulus, inv, bits, t)
      })
    }

    /// `value * value / 2^bits` modulo `modulus`, placing working space according to `place`.
    /// Requires `bits <= B * N` and both values below `2^bits`.
    pub(crate) fn square_redc_bits_at<const N: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
      inv: u64,
      bits: u32,
      place: Work,
    ) -> Option<[Limb; N]> {
      if bits == 0 {
        return Some([0; N]);
      }
      if !montgomery_inverse_matches(modulus, inv, bits) {
        return None;
      }
      let a = significant_limbs(value);
      if a == 0 {
        return Some([0; N]);
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { spills(square_redc_fast_arrays(N), N) } {
        const {
          assert!(
            square_redc_bound(N, THRESHOLDS) <= square_redc_fast_arrays(N).saturating_mul(N)
          )
        };
        let [m0, ..] = modulus as &[Limb] else {
          return None;
        };
        let inv = montgomery_limb_inverse(*m0, inv);
        let m = significant_limbs(modulus);
        let need = square_redc_need(a, m, bits, THRESHOLDS);
        return Some(with_work(need, |work| {
          square_redc_in(value, modulus, inv, bits, work, THRESHOLDS)
        }));
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      square_redc_bits(value, modulus, inv, bits)
    }

    /// The remainder of `limbs` divided by a nonzero single limb `divisor`, without writing a
    /// quotient: short slices below `RECIPROCAL_LIMBS` divide from the top limb down, and longer
    /// slices divide by the shifted divisor's reciprocal.
    const fn remainder_by_limb(limbs: &[Limb], divisor: Limb) -> Limb {
      debug_assert!(divisor != 0, "attempt to divide by zero");
      let len = slice_significant(limbs);
      if len < RECIPROCAL_LIMBS {
        let mut remainder: Limb = 0;
        let mut i = len;
        if i > 0 {
          i -= 1;
          remainder = limbs[i] % divisor;
        }
        while i > 0 {
          i -= 1;
          remainder = $div_rem_wide(remainder, limbs[i], divisor).1;
        }
        return remainder;
      }
      let shift = divisor.leading_zeros();
      let d = divisor << shift;
      let v = $reciprocal(d);
      let mut remainder = if shift == 0 {
        0
      } else {
        limbs[len - 1] >> (Limb::BITS - shift)
      };
      let mut i = len;
      while i > 0 {
        i -= 1;
        let mut limb = limbs[i] << shift;
        if shift > 0 && i > 0 {
          limb |= limbs[i - 1] >> (Limb::BITS - shift);
        }
        if remainder == 0 {
          remainder = if limb >= d { limb - d } else { limb };
        } else {
          remainder = div_2by1(remainder, limb, d, v).1;
        }
      }
      remainder >> shift
    }

    /// Returns `true` when reducing the trimmed slice `value` modulo the trimmed slice `modulus`
    /// requires working space: a modulus of at least two limbs and a dividend either longer than
    /// the modulus or at least `B / 2` bits wider at the same limb length.
    const fn rem_slice_takes_work(value: &[Limb], modulus: &[Limb]) -> bool {
      let (vn, mn) = (value.len(), modulus.len());
      mn >= 2
        && (vn > mn
          || (vn == mn
            && modulus[mn - 1].leading_zeros() >= value[vn - 1].leading_zeros() + Limb::BITS / 2))
    }

    /// Exact limbs of working space that `residue_into` uses for a dividend of `vn` significant
    /// limbs and a modulus of `mn` significant limbs when `rem_slice_takes_work` holds.
    pub(crate) const fn rem_slice_need(vn: usize, mn: usize, t: Thresholds) -> usize {
      if mn < 2 || vn < mn {
        return 0;
      }
      let halves = if mn >= t.division_halves && vn >= mn + t.division_halves {
        (vn + 1 - mn)
          + larger(
            divide_by_halves_need(vn, mn, t),
            divide_by_halves_need(vn + 1, mn, t),
          )
      } else {
        0
      };
      vn + 1 + mn + halves
    }

    /// Writes `value % modulus` into `out` (of length `modulus.len() >= 1`), for trimmed `value`
    /// and nonzero trimmed `modulus`, using `work` only when `rem_slice_takes_work` holds.
    const fn residue_into(
      out: &mut [Limb],
      value: &[Limb],
      modulus: &[Limb],
      work: &mut [Limb],
      t: Thresholds,
    ) {
      let (vn, mn) = (value.len(), modulus.len());
      debug_assert!(mn >= 1 && out.len() == mn, "invalid residue_into lengths");
      if matches!(cmp_slices(value, modulus), Ordering::Less) {
        let mut i = 0;
        while i < vn {
          out[i] = value[i];
          i += 1;
        }
        while i < mn {
          out[i] = 0;
          i += 1;
        }
        return;
      }
      if mn == 1 {
        out[0] = remainder_by_limb(value, modulus[0]);
        return;
      }
      if vn == mn
        && modulus[mn - 1].leading_zeros() < value[vn - 1].leading_zeros() + Limb::BITS / 2
      {
        let vz = value[vn - 1].leading_zeros();
        let mz = modulus[mn - 1].leading_zeros();
        let mut i = 0;
        while i < mn {
          out[i] = value[i];
          i += 1;
        }
        if vz == mz {
          let borrow = sub_assign(out, modulus);
          debug_assert!(!borrow, "same-bit-length remainder borrowed");
        } else {
          let est = top_bits(value[vn - 1], value[vn - 2], vz)
            / top_bits(modulus[mn - 1], modulus[mn - 2], vz);
          if submul_limb(out, 0, modulus, mn, est) != 0 {
            let carry = add_n(out, modulus);
            debug_assert!(carry, "the add-back cancels the borrow");
          }
        }
        return;
      }
      debug_assert!(
        work.len() >= rem_slice_need(vn, mn, t),
        "the working space is short"
      );
      let (np, rest) = work.split_at_mut(vn + 1);
      let (dp, rest) = rest.split_at_mut(mn);
      let shift = modulus[mn - 1].leading_zeros();
      let lost = shift_left_into(dp, modulus, mn, shift);
      debug_assert!(lost == 0, "normalization dropped divisor bits");
      let top = shift_left_into(np, value, vn, shift);
      np[vn] = top;
      let nn = if top != 0 { vn + 1 } else { vn };
      let (np, _) = np.split_at_mut(nn);
      let v = reciprocal_pair(dp[mn - 1], dp[mn - 2]);
      if mn >= t.division_halves && vn >= mn + t.division_halves {
        let qn = nn - mn;
        let (qp, scratch) = rest.split_at_mut(qn);
        let _ = divide_by_halves(qp, np, dp, v, scratch, t);
      } else {
        let _ = divide_schoolbook(np, dp, v);
      }
      let mut i = 0;
      while i < mn {
        let mut limb = np[i] >> shift;
        if shift > 0 && i + 1 < mn {
          limb |= np[i + 1] << (Limb::BITS - shift);
        }
        out[i] = limb;
        i += 1;
      }
    }

    /// Builds a strictly increasing geometric ladder of at most 170 limb lengths from `min_t` up
    /// to `n`, independent of `n` at every interior point so monotone recurrences evaluated along
    /// the ladder stay monotone in `n`.
    const fn build_up_ladder(n: usize, min_t: usize) -> ([usize; 170], usize) {
      let mut pts = [0usize; 170];
      let mut len = 0;
      let mut cur = min_t;
      while cur < n {
        pts[len] = cur;
        len += 1;
        let step = if cur >= 3 { cur / 3 } else { 1 };
        if step >= n - cur {
          break;
        }
        cur += step;
      }
      pts[len] = n;
      len += 1;
      (pts, len)
    }

    /// Reads the value at the smallest ladder point in `pts[..end]` that is at least `target`, or
    /// zero below `min_t`.
    const fn lookup_up_ladder(
      pts: &[usize; 170],
      dp: &[usize; 170],
      end: usize,
      target: usize,
      min_t: usize,
    ) -> usize {
      if target < min_t {
        return 0;
      }
      let mut j = end - 1;
      while j > 0 && pts[j - 1] >= target {
        j -= 1;
      }
      dp[j]
    }

    /// Monotone `O(log n)` upper bound on `square_need(r, t)` for all `1 <= r <= n`.
    pub(crate) const fn square_need_upto(n: usize, t: Thresholds) -> usize {
      let min_t = larger(t.square_karatsuba, 2);
      if n < min_t {
        return 0;
      }
      let (pts, len) = build_up_ladder(n, min_t);
      let mut dp = [0usize; 170];
      let mut i = 0;
      while i < len {
        let x = pts[i];
        let mut best = if i > 0 { dp[i - 1] } else { 0 };
        let r_k = if t.square_toom3 > min_t {
          smaller(x, t.square_toom3 - 1)
        } else {
          0
        };
        if r_k >= min_t {
          let hk = r_k - r_k / 2;
          best = larger(
            best,
            hk.saturating_mul(2)
              .saturating_add(lookup_up_ladder(&pts, &dp, i, hk, min_t)),
          );
        }
        let min_3 = larger(t.square_toom3, 3);
        if x >= min_3 {
          let r_3 = if t.square_toom4 > t.square_toom3 {
            smaller(x, t.square_toom4 - 1)
          } else {
            x
          };
          if r_3 >= min_3 {
            let k3 = r_3.div_ceil(3);
            best = larger(
              best,
              k3.saturating_mul(6)
                .saturating_add(6)
                .saturating_add(lookup_up_ladder(&pts, &dp, i, k3 + 1, min_t)),
            );
          }
        }
        if x >= larger(t.square_toom4, 4) {
          let k4 = x.div_ceil(4);
          let rec = larger(k4 + 1, lookup_up_ladder(&pts, &dp, i, k4 + 1, min_t));
          best = larger(
            best,
            k4.saturating_mul(8).saturating_add(8).saturating_add(rec),
          );
        }
        dp[i] = best;
        i += 1;
      }
      dp[len - 1]
    }

    /// Monotone `O(log n)` upper bound on `multiply_need(a, b, t)` for all `1 <= b <= a <= n`.
    pub(crate) const fn mul_bal_need_upto(n: usize, t: Thresholds) -> usize {
      let min_t = larger(t.karatsuba, 2);
      if n < min_t {
        return 0;
      }
      let (pts, len) = build_up_ladder(n, min_t);
      let mut dp = [0usize; 170];
      let mut i = 0;
      while i < len {
        let x = pts[i];
        let mut best = if i > 0 { dp[i - 1] } else { 0 };
        let h = x - x / 2;
        best = larger(
          best,
          h.saturating_mul(2)
            .saturating_add(lookup_up_ladder(&pts, &dp, i, h, min_t)),
        );
        if x >= larger(t.toom3, 3) {
          let k3 = x.div_ceil(3);
          best = larger(
            best,
            k3.saturating_mul(6)
              .saturating_add(6)
              .saturating_add(lookup_up_ladder(&pts, &dp, i, k3 + 1, min_t)),
          );
        }
        if x >= larger(t.toom4, 4) {
          let k4 = x.div_ceil(4);
          let rec = larger(k4 + 1, lookup_up_ladder(&pts, &dp, i, k4 + 1, min_t));
          best = larger(
            best,
            k4.saturating_mul(8).saturating_add(8).saturating_add(rec),
          );
        }
        dp[i] = best;
        i += 1;
      }
      dp[len - 1]
    }

    /// Monotone `O(log n)` upper bound on `multiply_need(a, b, t)` for `1 <= a <= an` and
    /// `1 <= b <= bn`.
    const fn multiply_need_upto(an: usize, bn: usize, t: Thresholds) -> usize {
      let (an, bn) = if an < bn { (bn, an) } else { (an, bn) };
      let min_t = larger(t.karatsuba, 2);
      if bn < min_t {
        return 0;
      }
      let mut best = 0;
      let b_p2 = smaller(bn, an / 2);
      if b_p2 >= min_t {
        best = larger(
          best,
          b_p2.saturating_mul(2).saturating_add(mul_bal_need_upto(b_p2, t)),
        );
      }
      let b_p1 = smaller(bn, an.div_ceil(2));
      if b_p1 >= min_t {
        best = larger(
          best,
          (b_p1.saturating_mul(2) - 1).saturating_add(mul_bal_need_upto(b_p1, t)),
        );
      }
      let a_k = smaller(an, bn.saturating_mul(2) - 1);
      if a_k >= min_t {
        let hk = a_k - a_k / 2;
        best = larger(
          best,
          hk.saturating_mul(2).saturating_add(mul_bal_need_upto(hk, t)),
        );
      }
      let k3_max = (bn - 1) / 2;
      if k3_max >= 1 {
        let a_3 = smaller(an, k3_max.saturating_mul(3));
        if a_3 >= larger(t.toom3, 3) {
          let k3 = a_3.div_ceil(3);
          best = larger(
            best,
            k3.saturating_mul(6)
              .saturating_add(6)
              .saturating_add(mul_bal_need_upto(k3 + 1, t)),
          );
        }
      }
      let k4_max = (bn - 1) / 3;
      if k4_max >= 1 {
        let a_4 = smaller(an, k4_max.saturating_mul(4));
        if a_4 >= larger(t.toom4, 4) {
          let k4 = a_4.div_ceil(4);
          let rec = larger(k4 + 1, mul_bal_need_upto(k4 + 1, t));
          best = larger(
            best,
            k4.saturating_mul(8).saturating_add(8).saturating_add(rec),
          );
        }
      }
      best
    }

    /// Monotone `O(log n)` upper bound on `divide_halves_need(m, t)` for `m <= n`.
    const fn divide_halves_need_upto(n: usize, t: Thresholds) -> usize {
      let mut best = 0;
      let mut cur = n;
      let min_d = larger(t.division_halves, 2);
      while cur >= min_d {
        let hi = cur.div_ceil(2);
        let lo = cur / 2;
        best = larger(best, cur.saturating_add(multiply_need_upto(hi, lo, t)));
        cur = hi;
      }
      best
    }

    /// Monotone `O(log mn)` upper bound on `rem_wide_total_need(p, mn, t)` for `1 <= p <= 2 * mn`.
    pub(crate) const fn rem_wide_2mn_upto(mn: usize, t: Thresholds) -> usize {
      if mn < 2 {
        return mn.saturating_mul(2);
      }
      if mn < t.division_halves {
        return mn.saturating_mul(3).saturating_add(1);
      }
      let mut best = mn
        .saturating_mul(4)
        .saturating_add(2)
        .saturating_add(divide_halves_need_upto(mn, t));
      if mn >= t.division_halves.saturating_add(t.karatsuba) {
        let m_hi = mn.saturating_mul(2) / 3;
        let half = mn / 2;
        let third = mn / 3;
        let b1 = mn
          .saturating_mul(3)
          .saturating_add(2)
          .saturating_add(m_hi.saturating_mul(2))
          .saturating_add(multiply_need_upto(m_hi, half, t));
        let b2 = mn
          .saturating_mul(3)
          .saturating_add(2)
          .saturating_add(half.saturating_mul(2))
          .saturating_add(multiply_need_upto(mn - t.division_halves, half, t));
        let b3 = mn
          .saturating_mul(5)
          .saturating_add(2)
          .saturating_add(mul_bal_need_upto(third, t));
        best = larger(larger(best, b1), larger(b2, b3));
      }
      best
    }

    /// Total limbs of `work` that `rem_wide_in` touches when `work[..pn]` holds the dividend and
    /// `divisor` has `mn` significant limbs.
    pub(crate) const fn rem_wide_total_need(pn: usize, mn: usize, t: Thresholds) -> usize {
      if mn < 2 || pn < mn {
        return pn;
      }
      let halves = if mn >= t.division_halves && pn >= mn + t.division_halves {
        (pn + 1 - mn)
          + larger(
            divide_by_halves_need(pn, mn, t),
            divide_by_halves_need(pn + 1, mn, t),
          )
      } else {
        0
      };
      pn + 1 + mn + halves
    }

    /// Reduces the dividend in `work[..pn]` modulo the nonzero trimmed `divisor` in place, writing
    /// `divisor.len()` remainder limbs into `out`. Requires `work` to hold at least
    /// `rem_wide_total_need(pn_sig, divisor.len(), t)` limbs, where `pn_sig` is the significant
    /// length of `work[..pn]`.
    const fn rem_wide_in(
      out: &mut [Limb],
      work: &mut [Limb],
      pn: usize,
      divisor: &[Limb],
      t: Thresholds,
    ) {
      let mn = divisor.len();
      debug_assert!(
        mn >= 1 && out.len() == mn && work.len() >= pn,
        "invalid rem_wide_in lengths"
      );
      let pn_sig = slice_significant(work.split_at(pn).0);
      if pn_sig < mn {
        let mut i = 0;
        while i < pn_sig {
          out[i] = work[i];
          i += 1;
        }
        while i < mn {
          out[i] = 0;
          i += 1;
        }
        return;
      }
      if mn == 1 {
        out[0] = remainder_by_limb(work.split_at(pn_sig).0, divisor[0]);
        return;
      }
      debug_assert!(
        work.len() >= rem_wide_total_need(pn_sig, mn, t),
        "the working space is short"
      );
      let (dividend, rest) = work.split_at_mut(pn_sig + 1);
      let (dp, after_dp) = rest.split_at_mut(mn);
      let shift = divisor[mn - 1].leading_zeros();
      let lost = shift_left_into(dp, divisor, mn, shift);
      debug_assert!(lost == 0, "normalization dropped divisor bits");
      let top = if shift == 0 {
        0
      } else {
        shl_assign(dividend.split_at_mut(pn_sig).0, shift)
      };
      dividend[pn_sig] = top;
      let nn = if top != 0 { pn_sig + 1 } else { pn_sig };
      let (np, _) = dividend.split_at_mut(nn);
      let v = reciprocal_pair(dp[mn - 1], dp[mn - 2]);
      if mn >= t.division_halves && pn_sig >= mn + t.division_halves {
        let qn = nn - mn;
        let (qp, scratch) = after_dp.split_at_mut(qn);
        let _ = divide_by_halves(qp, np, dp, v, scratch, t);
      } else {
        let _ = divide_schoolbook(np, dp, v);
      }
      let mut i = 0;
      while i < mn {
        let mut limb = np[i] >> shift;
        if shift > 0 && i + 1 < mn {
          limb |= np[i + 1] << (Limb::BITS - shift);
        }
        out[i] = limb;
        i += 1;
      }
    }

    /// Exact limbs of working space that `mul_mod_in` uses for nonzero operands of `la` and `lb`
    /// significant limbs and a modulus above one of `mn` significant limbs: covers both `pn` and
    /// `pn - 1` significant product limbs, since division scratch is not monotone across crossover
    /// lengths.
    const fn mul_mod_need(la: usize, lb: usize, mn: usize, t: Thresholds) -> usize {
      let pn = la + lb;
      larger(
        pn + multiply_need(la, lb, t),
        larger(
          rem_wide_total_need(pn, mn, t),
          rem_wide_total_need(pn.saturating_sub(1), mn, t),
        ),
      )
    }

    /// Closed-form bound on `mul_mod_need` for any operands of a storage of `n` limbs: zero at no
    /// limbs, two at one limb, `3 * n + 1` below `t.karatsuba` and `t.division_halves`, `5 * n`
    /// below `t.division_halves`, and `7 * n` from there. Saturates on overflow.
    const fn mul_mod_bound(n: usize, t: Thresholds) -> usize {
      if n == 0 {
        0
      } else if n == 1 {
        2
      } else if n < smaller(t.karatsuba, t.division_halves) {
        n.saturating_mul(3).saturating_add(1)
      } else if n < t.division_halves {
        n.saturating_mul(5)
      } else {
        n.saturating_mul(7)
      }
    }

    /// Working arrays declared by `mul_mod` for a storage of `n` limbs.
    const fn mul_mod_arrays(n: usize) -> usize {
      if n == 0 {
        0
      } else if n == 1 {
        2
      } else if n < smaller(THRESHOLDS.karatsuba, THRESHOLDS.division_halves) {
        4
      } else if n < THRESHOLDS.division_halves {
        5
      } else {
        7
      }
    }

    /// `lhs * rhs` modulo `modulus` for nonzero operands and `modulus > 1`, computed in `work` of
    /// at least `mul_mod_need(la, lb, mn, t)` limbs: multiplies `lhs[..la]` and `rhs[..lb]` into
    /// `work[..la + lb]` and reduces the wide product in place.
    const fn mul_mod_in<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      work: &mut [Limb],
      t: Thresholds,
    ) -> [Limb; N] {
      let (la, lb, mn) = (
        significant_limbs(lhs),
        significant_limbs(rhs),
        significant_limbs(modulus),
      );
      debug_assert!(
        la >= 1 && lb >= 1 && mn >= 1 && work.len() >= mul_mod_need(la, lb, mn, t),
        "the working space is short"
      );
      let pn = la + lb;
      let (prod, scratch) = work.split_at_mut(pn);
      multiply(prod, lhs.split_at(la).0, rhs.split_at(lb).0, scratch, t);
      let mut out = [0; N];
      rem_wide_in(
        out.split_at_mut(mn).0,
        work,
        pn,
        modulus.split_at(mn).0,
        t,
      );
      out
    }

    /// `mul_mod_in` with `K` arrays of the storage as its working space, or with the local buffer
    /// when `K * N > LOCAL_LIMBS` and the operands' need fits in `LOCAL_LIMBS`.
    const fn mul_mod_on<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
    ) -> [Limb; N] {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } {
        let (la, lb, mn) = (
          significant_limbs(lhs),
          significant_limbs(rhs),
          significant_limbs(modulus),
        );
        let need = mul_mod_need(la, lb, mn, THRESHOLDS);
        if need <= LOCAL_LIMBS {
          let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
          return mul_mod_in(lhs, rhs, modulus, local.split_at_mut(need).0, THRESHOLDS);
        }
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      mul_mod_in(lhs, rhs, modulus, work.as_flattened_mut(), THRESHOLDS)
    }

    /// `lhs * rhs` modulo `modulus`, or `None` if `modulus` is zero.
    pub(crate) const fn mul_mod<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
    ) -> Option<[Limb; N]> {
      let mn = significant_limbs(modulus);
      if mn == 0 {
        return None;
      }
      if is_one(modulus) {
        return Some([0; N]);
      }
      if significant_limbs(lhs) == 0 || significant_limbs(rhs) == 0 {
        return Some([0; N]);
      }
      const {
        assert!(mul_mod_bound(N, THRESHOLDS) <= mul_mod_arrays(N).saturating_mul(N))
      };
      Some(if const { mul_mod_arrays(N) == 7 } {
        mul_mod_on::<N, 7>(lhs, rhs, modulus)
      } else if const { mul_mod_arrays(N) == 5 } {
        mul_mod_on::<N, 5>(lhs, rhs, modulus)
      } else if const { mul_mod_arrays(N) == 4 } {
        mul_mod_on::<N, 4>(lhs, rhs, modulus)
      } else {
        mul_mod_on::<N, 2>(lhs, rhs, modulus)
      })
    }

    /// `lhs * rhs` modulo `modulus`, placing working space according to `place`.
    pub(crate) fn mul_mod_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      place: Work,
    ) -> Option<[Limb; N]> {
      let mn = significant_limbs(modulus);
      if mn == 0 {
        return None;
      }
      if is_one(modulus) {
        return Some([0; N]);
      }
      let (la, lb) = (significant_limbs(lhs), significant_limbs(rhs));
      if la == 0 || lb == 0 {
        return Some([0; N]);
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { spills(mul_mod_arrays(N), N) } {
        const {
          assert!(mul_mod_bound(N, THRESHOLDS) <= mul_mod_arrays(N).saturating_mul(N))
        };
        let need = mul_mod_need(la, lb, mn, THRESHOLDS);
        return Some(with_work(need, |work| {
          mul_mod_in(lhs, rhs, modulus, work, THRESHOLDS)
        }));
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      mul_mod(lhs, rhs, modulus)
    }

    /// Exact limbs of working space that `add_mod_in` and `sub_mod_in` use for trimmed slices
    /// `lhs`, `rhs` and nonzero `modulus`: zero whenever at most one multi-limb residue is needed
    /// and it takes no division working space, and otherwise the larger of the first residue's
    /// working space and the second residue's buffer plus its working space.
    const fn add_mod_need(
      lhs: &[Limb],
      rhs: &[Limb],
      modulus: &[Limb],
      t: Thresholds,
    ) -> usize {
      let mn = modulus.len();
      if mn < 2 {
        return 0;
      }
      let lhs_below = matches!(cmp_slices(lhs, modulus), Ordering::Less);
      let rhs_below = matches!(cmp_slices(rhs, modulus), Ordering::Less);
      let lhs_work = rem_slice_takes_work(lhs, modulus);
      let rhs_work = rem_slice_takes_work(rhs, modulus);
      if rhs_below {
        if lhs_work {
          rem_slice_need(lhs.len(), mn, t)
        } else {
          0
        }
      } else if lhs_below {
        if rhs_work {
          rem_slice_need(rhs.len(), mn, t)
        } else {
          0
        }
      } else {
        let first = if lhs_work {
          rem_slice_need(lhs.len(), mn, t)
        } else {
          0
        };
        let second = mn + if rhs_work {
          rem_slice_need(rhs.len(), mn, t)
        } else {
          0
        };
        larger(first, second)
      }
    }

    /// Closed-form bound on `add_mod_need` for any operands of a storage of `n` limbs: zero below
    /// two limbs, `3 * n + 1` below the storages where the division by halves runs, and `5 * n`
    /// from there. Saturates on overflow.
    pub(crate) const fn add_mod_bound(n: usize, t: Thresholds) -> usize {
      if n < 2 {
        0
      } else if n < t.division_halves.saturating_mul(2) {
        n.saturating_mul(3).saturating_add(1)
      } else {
        n.saturating_mul(5)
      }
    }

    /// Working arrays declared by `add_mod` and `sub_mod` for a storage of `n` limbs.
    pub(crate) const fn add_mod_arrays(n: usize) -> usize {
      if n < 2 {
        0
      } else if n < 2 * THRESHOLDS.division_halves {
        4
      } else {
        5
      }
    }

    /// `lhs + rhs` modulo `modulus` for trimmed slices when `add_mod_need` is zero (`modulus` of
    /// one limb, or at least one operand below `modulus` while the other takes no working space).
    const fn add_mod_short<const N: usize>(
      lhs: &[Limb],
      rhs: &[Limb],
      modulus: &[Limb],
    ) -> [Limb; N] {
      let mn = modulus.len();
      let mut out = [0; N];
      if mn == 1 {
        let m0 = modulus[0];
        if m0 > 1 {
          let l0 = if lhs.is_empty() {
            0
          } else if lhs.len() == 1 && lhs[0] < m0 {
            lhs[0]
          } else {
            remainder_by_limb(lhs, m0)
          };
          let r0 = if rhs.is_empty() {
            0
          } else if rhs.len() == 1 && rhs[0] < m0 {
            rhs[0]
          } else {
            remainder_by_limb(rhs, m0)
          };
          let (sum, carry) = l0.overflowing_add(r0);
          out[0] = if carry || sum >= m0 {
            sum.wrapping_sub(m0)
          } else {
            sum
          };
        }
        return out;
      }
      let out_mn = out.split_at_mut(mn).0;
      let carry = if matches!(cmp_slices(rhs, modulus), Ordering::Less) {
        residue_into(out_mn, lhs, modulus, &mut [], THRESHOLDS);
        add_assign(out_mn, rhs)
      } else {
        residue_into(out_mn, rhs, modulus, &mut [], THRESHOLDS);
        add_assign(out_mn, lhs)
      };
      if carry || !is_below(out_mn, 0, modulus) {
        let borrow = sub_assign(out_mn, modulus);
        debug_assert!(borrow == carry, "modular addition adjustment mismatched");
      }
      out
    }

    /// `lhs + rhs` modulo `modulus` when `add_mod_need` is positive, computed in `out` and `work`.
    const fn add_mod_in<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      work: &mut [Limb],
      t: Thresholds,
    ) -> [Limb; N] {
      let (la, lb, mn) = (
        significant_limbs(lhs),
        significant_limbs(rhs),
        significant_limbs(modulus),
      );
      let (lhs_s, rhs_s, mod_s) = (
        lhs.split_at(la).0,
        rhs.split_at(lb).0,
        modulus.split_at(mn).0,
      );
      debug_assert!(
        mn >= 2 && work.len() >= add_mod_need(lhs_s, rhs_s, mod_s, t),
        "the working space is short"
      );
      let mut out = [0; N];
      let out_mn = out.split_at_mut(mn).0;
      let carry = if matches!(cmp_slices(rhs_s, mod_s), Ordering::Less) {
        residue_into(out_mn, lhs_s, mod_s, work, t);
        add_assign(out_mn, rhs_s)
      } else if matches!(cmp_slices(lhs_s, mod_s), Ordering::Less) {
        residue_into(out_mn, rhs_s, mod_s, work, t);
        add_assign(out_mn, lhs_s)
      } else {
        residue_into(out_mn, lhs_s, mod_s, work, t);
        let (rhs_r, rest) = work.split_at_mut(mn);
        residue_into(rhs_r, rhs_s, mod_s, rest, t);
        add_n(out_mn, rhs_r)
      };
      if carry || !is_below(out_mn, 0, mod_s) {
        let borrow = sub_assign(out_mn, mod_s);
        debug_assert!(borrow == carry, "modular addition adjustment mismatched");
      }
      out
    }

    /// `add_mod_in` with `K` arrays of the storage as its working space, or with the local buffer
    /// for short operands of a wide storage.
    const fn add_mod_on<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      need: usize,
    ) -> [Limb; N] {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } && need <= LOCAL_LIMBS {
        let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
        return add_mod_in(lhs, rhs, modulus, local.split_at_mut(need).0, THRESHOLDS);
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      add_mod_in(lhs, rhs, modulus, work.as_flattened_mut(), THRESHOLDS)
    }

    /// `lhs + rhs` modulo `modulus`, or `None` if `modulus` is zero.
    pub(crate) const fn add_mod<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
    ) -> Option<[Limb; N]> {
      let mn = significant_limbs(modulus);
      if mn == 0 {
        return None;
      }
      let (la, lb) = (significant_limbs(lhs), significant_limbs(rhs));
      let (lhs_s, rhs_s, mod_s) = (
        lhs.split_at(la).0,
        rhs.split_at(lb).0,
        modulus.split_at(mn).0,
      );
      let need = add_mod_need(lhs_s, rhs_s, mod_s, THRESHOLDS);
      if need == 0 {
        return Some(add_mod_short(lhs_s, rhs_s, mod_s));
      }
      const {
        assert!(add_mod_bound(N, THRESHOLDS) <= add_mod_arrays(N).saturating_mul(N))
      };
      Some(if const { add_mod_arrays(N) == 5 } {
        add_mod_on::<N, 5>(lhs, rhs, modulus, need)
      } else {
        add_mod_on::<N, 4>(lhs, rhs, modulus, need)
      })
    }

    /// `lhs + rhs` modulo `modulus`, placing working space according to `place`.
    pub(crate) fn add_mod_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      place: Work,
    ) -> Option<[Limb; N]> {
      let mn = significant_limbs(modulus);
      if mn == 0 {
        return None;
      }
      let (la, lb) = (significant_limbs(lhs), significant_limbs(rhs));
      let (lhs_s, rhs_s, mod_s) = (
        lhs.split_at(la).0,
        rhs.split_at(lb).0,
        modulus.split_at(mn).0,
      );
      let need = add_mod_need(lhs_s, rhs_s, mod_s, THRESHOLDS);
      if need == 0 {
        return Some(add_mod_short(lhs_s, rhs_s, mod_s));
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { spills(add_mod_arrays(N), N) } {
        const {
          assert!(add_mod_bound(N, THRESHOLDS) <= add_mod_arrays(N).saturating_mul(N))
        };
        return Some(with_work(need, |work| {
          add_mod_in(lhs, rhs, modulus, work, THRESHOLDS)
        }));
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      add_mod(lhs, rhs, modulus)
    }

    /// Subtracts `acc` from `lhs` (padded with zeros to `acc.len()`) in place in `acc`, returning
    /// whether the subtraction borrowed.
    const fn sub_from_padded(acc: &mut [Limb], lhs: &[Limb]) -> bool {
      let mut borrow = false;
      let mut i = 0;
      while i < acc.len() {
        let l = if i < lhs.len() { lhs[i] } else { 0 };
        let (partial, first) = l.overflowing_sub(acc[i]);
        let (limb, second) = partial.overflowing_sub(borrow as Limb);
        acc[i] = limb;
        borrow = first || second;
        i += 1;
      }
      borrow
    }

    /// `lhs - rhs` modulo `modulus` for trimmed slices when `add_mod_need` is zero.
    const fn sub_mod_short<const N: usize>(
      lhs: &[Limb],
      rhs: &[Limb],
      modulus: &[Limb],
    ) -> [Limb; N] {
      let mn = modulus.len();
      let mut out = [0; N];
      if mn == 1 {
        let m0 = modulus[0];
        if m0 > 1 {
          let l0 = if lhs.is_empty() {
            0
          } else if lhs.len() == 1 && lhs[0] < m0 {
            lhs[0]
          } else {
            remainder_by_limb(lhs, m0)
          };
          let r0 = if rhs.is_empty() {
            0
          } else if rhs.len() == 1 && rhs[0] < m0 {
            rhs[0]
          } else {
            remainder_by_limb(rhs, m0)
          };
          let (diff, borrow) = l0.overflowing_sub(r0);
          out[0] = if borrow { diff.wrapping_add(m0) } else { diff };
        }
        return out;
      }
      let out_mn = out.split_at_mut(mn).0;
      let borrow = if matches!(cmp_slices(rhs, modulus), Ordering::Less) {
        residue_into(out_mn, lhs, modulus, &mut [], THRESHOLDS);
        sub_assign(out_mn, rhs)
      } else {
        residue_into(out_mn, rhs, modulus, &mut [], THRESHOLDS);
        sub_from_padded(out_mn, lhs)
      };
      if borrow {
        let carry = add_n(out_mn, modulus);
        debug_assert!(carry, "modular subtraction add-back did not carry");
      }
      out
    }

    /// `lhs - rhs` modulo `modulus` when `add_mod_need` is positive, computed in `out` and `work`.
    const fn sub_mod_in<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      work: &mut [Limb],
      t: Thresholds,
    ) -> [Limb; N] {
      let (la, lb, mn) = (
        significant_limbs(lhs),
        significant_limbs(rhs),
        significant_limbs(modulus),
      );
      let (lhs_s, rhs_s, mod_s) = (
        lhs.split_at(la).0,
        rhs.split_at(lb).0,
        modulus.split_at(mn).0,
      );
      debug_assert!(
        mn >= 2 && work.len() >= add_mod_need(lhs_s, rhs_s, mod_s, t),
        "the working space is short"
      );
      let mut out = [0; N];
      let out_mn = out.split_at_mut(mn).0;
      let borrow = if matches!(cmp_slices(rhs_s, mod_s), Ordering::Less) {
        residue_into(out_mn, lhs_s, mod_s, work, t);
        sub_assign(out_mn, rhs_s)
      } else if matches!(cmp_slices(lhs_s, mod_s), Ordering::Less) {
        residue_into(out_mn, rhs_s, mod_s, work, t);
        sub_from_padded(out_mn, lhs_s)
      } else {
        residue_into(out_mn, lhs_s, mod_s, work, t);
        let (rhs_r, rest) = work.split_at_mut(mn);
        residue_into(rhs_r, rhs_s, mod_s, rest, t);
        sub_assign(out_mn, rhs_r)
      };
      if borrow {
        let carry = add_n(out_mn, mod_s);
        debug_assert!(carry, "modular subtraction add-back did not carry");
      }
      out
    }

    /// `sub_mod_in` with `K` arrays of the storage as its working space, or with the local buffer
    /// for short operands of a wide storage.
    const fn sub_mod_on<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      need: usize,
    ) -> [Limb; N] {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } && need <= LOCAL_LIMBS {
        let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
        return sub_mod_in(lhs, rhs, modulus, local.split_at_mut(need).0, THRESHOLDS);
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      sub_mod_in(lhs, rhs, modulus, work.as_flattened_mut(), THRESHOLDS)
    }

    /// `lhs - rhs` modulo `modulus`, or `None` if `modulus` is zero.
    pub(crate) const fn sub_mod<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
    ) -> Option<[Limb; N]> {
      let mn = significant_limbs(modulus);
      if mn == 0 {
        return None;
      }
      let (la, lb) = (significant_limbs(lhs), significant_limbs(rhs));
      let (lhs_s, rhs_s, mod_s) = (
        lhs.split_at(la).0,
        rhs.split_at(lb).0,
        modulus.split_at(mn).0,
      );
      let need = add_mod_need(lhs_s, rhs_s, mod_s, THRESHOLDS);
      if need == 0 {
        return Some(sub_mod_short(lhs_s, rhs_s, mod_s));
      }
      const {
        assert!(add_mod_bound(N, THRESHOLDS) <= add_mod_arrays(N).saturating_mul(N))
      };
      Some(if const { add_mod_arrays(N) == 5 } {
        sub_mod_on::<N, 5>(lhs, rhs, modulus, need)
      } else {
        sub_mod_on::<N, 4>(lhs, rhs, modulus, need)
      })
    }

    /// `lhs - rhs` modulo `modulus`, placing working space according to `place`.
    pub(crate) fn sub_mod_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      place: Work,
    ) -> Option<[Limb; N]> {
      let mn = significant_limbs(modulus);
      if mn == 0 {
        return None;
      }
      let (la, lb) = (significant_limbs(lhs), significant_limbs(rhs));
      let (lhs_s, rhs_s, mod_s) = (
        lhs.split_at(la).0,
        rhs.split_at(lb).0,
        modulus.split_at(mn).0,
      );
      let need = add_mod_need(lhs_s, rhs_s, mod_s, THRESHOLDS);
      if need == 0 {
        return Some(sub_mod_short(lhs_s, rhs_s, mod_s));
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { spills(add_mod_arrays(N), N) } {
        const {
          assert!(add_mod_bound(N, THRESHOLDS) <= add_mod_arrays(N).saturating_mul(N))
        };
        return Some(with_work(need, |work| {
          sub_mod_in(lhs, rhs, modulus, work, THRESHOLDS)
        }));
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      sub_mod(lhs, rhs, modulus)
    }

    /// Closed-form bound on `neg_mod`'s working space for any operands of a storage of `n` limbs:
    /// zero below two limbs, `2 * n + 1` below the storages where the division by halves runs, and
    /// `4 * n` from there. Saturates on overflow.
    pub(crate) const fn neg_mod_bound(n: usize, t: Thresholds) -> usize {
      div_rem_bound(n, t)
    }

    /// Working arrays declared by `neg_mod` for a storage of `n` limbs.
    pub(crate) const fn neg_mod_arrays(n: usize) -> usize {
      if n < 2 {
        0
      } else if n < 2 * THRESHOLDS.division_halves {
        3
      } else {
        4
      }
    }

    /// `-value` modulo `modulus` for trimmed slices when `!rem_slice_takes_work(value, modulus)`.
    const fn neg_mod_short<const N: usize>(value: &[Limb], modulus: &[Limb]) -> [Limb; N] {
      let mn = modulus.len();
      let mut out = [0; N];
      let out_mn = out.split_at_mut(mn).0;
      residue_into(out_mn, value, modulus, &mut [], THRESHOLDS);
      if slice_significant(out_mn) > 0 {
        let borrow = rsub_assign(out_mn, modulus);
        debug_assert!(!borrow, "residue exceeded modulus");
      }
      out
    }

    /// `-value` modulo `modulus` when `rem_slice_takes_work` holds, computed in `out` and `work`.
    const fn neg_mod_in<const N: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
      work: &mut [Limb],
      t: Thresholds,
    ) -> [Limb; N] {
      let (vn, mn) = (significant_limbs(value), significant_limbs(modulus));
      debug_assert!(
        mn >= 2 && work.len() >= rem_slice_need(vn, mn, t),
        "the working space is short"
      );
      let mut out = [0; N];
      let out_mn = out.split_at_mut(mn).0;
      residue_into(out_mn, value.split_at(vn).0, modulus.split_at(mn).0, work, t);
      if slice_significant(out_mn) > 0 {
        let borrow = rsub_assign(out_mn, modulus.split_at(mn).0);
        debug_assert!(!borrow, "residue exceeded modulus");
      }
      out
    }

    /// `neg_mod_in` with `K` arrays of the storage as its working space, or with the local buffer
    /// for short operands of a wide storage.
    const fn neg_mod_on<const N: usize, const K: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
      need: usize,
    ) -> [Limb; N] {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } && need <= LOCAL_LIMBS {
        let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
        return neg_mod_in(value, modulus, local.split_at_mut(need).0, THRESHOLDS);
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      neg_mod_in(value, modulus, work.as_flattened_mut(), THRESHOLDS)
    }

    /// `-value` modulo `modulus`, or `None` if `modulus` is zero.
    pub(crate) const fn neg_mod<const N: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
    ) -> Option<[Limb; N]> {
      let mn = significant_limbs(modulus);
      if mn == 0 {
        return None;
      }
      let vn = significant_limbs(value);
      let (val_s, mod_s) = (value.split_at(vn).0, modulus.split_at(mn).0);
      if !rem_slice_takes_work(val_s, mod_s) {
        return Some(neg_mod_short(val_s, mod_s));
      }
      let need = rem_slice_need(vn, mn, THRESHOLDS);
      const {
        assert!(neg_mod_bound(N, THRESHOLDS) <= neg_mod_arrays(N).saturating_mul(N))
      };
      Some(if const { neg_mod_arrays(N) == 4 } {
        neg_mod_on::<N, 4>(value, modulus, need)
      } else {
        neg_mod_on::<N, 3>(value, modulus, need)
      })
    }

    /// `-value` modulo `modulus`, placing working space according to `place`.
    pub(crate) fn neg_mod_at<const N: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
      place: Work,
    ) -> Option<[Limb; N]> {
      let mn = significant_limbs(modulus);
      if mn == 0 {
        return None;
      }
      let vn = significant_limbs(value);
      let (val_s, mod_s) = (value.split_at(vn).0, modulus.split_at(mn).0);
      if !rem_slice_takes_work(val_s, mod_s) {
        return Some(neg_mod_short(val_s, mod_s));
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { spills(neg_mod_arrays(N), N) } {
        const {
          assert!(neg_mod_bound(N, THRESHOLDS) <= neg_mod_arrays(N).saturating_mul(N))
        };
        let need = rem_slice_need(vn, mn, THRESHOLDS);
        return Some(with_work(need, |work| {
          neg_mod_in(value, modulus, work, THRESHOLDS)
        }));
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      neg_mod(value, modulus)
    }

    /// Multiplicative inverse of `v` modulo `m` (`m >= 2`) in `u128`, without working space.
    pub(crate) const fn inv_mod_u128<const N: usize>(
      v: u128,
      m: u128,
    ) -> Option<[Limb; N]> {
      let mut r0 = m;
      let mut r1 = if v < m { v } else { v % m };
      let (mut t0, mut t1): (u128, u128) = (0, 1);
      let mut odd = false;
      while r1 != 0 {
        let mut r = r0 - r1;
        let mut q: u128 = 1;
        if r >= r1 {
          r -= r1;
          q = 2;
          if r >= r1 {
            r -= r1;
            q = 3;
            if r >= r1 {
              q = r0 / r1;
              r = r0 % r1;
            }
          }
        }
        (r0, r1) = (r1, r);
        (t0, t1) = (t1, t0 + q * t1);
        odd = !odd;
      }
      if r0 != 1 {
        return None;
      }
      Some(from_u128(if odd { t0 } else { m - t0 }))
    }

    /// Limbs of working space that `inv_mod_in` reserves for nonzero operands of `lv` and `lm`
    /// significant limbs (`lm >= 1`): the initial reduction into the result array, followed by
    /// Lehmer's cosequence reduction over `s1` (`lm`), `a` (`lm + 1`), `b` (`lm`), and the
    /// monotone division and cosequence-product scratch envelope across all intermediate lengths.
    pub(crate) const fn inv_mod_need(lv: usize, lm: usize, t: Thresholds) -> usize {
      let phase_a = if lm >= 2 && lv >= lm {
        rem_slice_need(lv, lm, t)
      } else {
        0
      };
      let two_div = t.division_halves.saturating_mul(2);
      let mut phase_b = if lm < smaller(t.karatsuba, two_div) {
        lm.saturating_mul(5).saturating_add(2)
      } else {
        lm.saturating_mul(7)
      };
      if lm >= two_div {
        let bn_bal = lm.saturating_add(1).saturating_mul(2) / 3;
        let m_third = lm.saturating_add(1) / 3;
        let div_extra = larger(
          divide_halves_need_upto(lm + 1 - t.division_halves, t),
          larger(
            bn_bal.saturating_add(multiply_need_upto(bn_bal, bn_bal / 2, t)),
            (lm.saturating_add(1).saturating_mul(4) / 3)
              .saturating_add(mul_bal_need_upto(m_third, t)),
          ),
        );
        phase_b = larger(
          phase_b,
          lm.saturating_mul(4).saturating_add(2).saturating_add(div_extra),
        );
      }
      if lm.saturating_add(1) >= t.karatsuba.saturating_mul(2) {
        let a_mid = lm.saturating_add(1).saturating_mul(2) / 3;
        let s_third = lm.saturating_add(1) / 3;
        let base = lm.saturating_mul(4).saturating_add(2);
        let mul_a = base
          .saturating_add(a_mid)
          .saturating_add(multiply_need_upto(a_mid, lm.saturating_add(1) / 2, t));
        let mul_b = base
          .saturating_add(lm.saturating_add(1).saturating_add(s_third))
          .saturating_add(mul_bal_need_upto(s_third, t));
        phase_b = larger(phase_b, larger(mul_a, mul_b));
      }
      if lm >= t.gcdext_long {
        phase_b = larger(
          phase_b,
          lm.saturating_mul(3)
            .saturating_add(1)
            .saturating_add(coseq_hgcd_step_need_upto(lm, t)),
        );
      }
      larger(phase_a, phase_b)
    }

    /// Closed-form bound on `inv_mod_need` for any operands of a storage of `n` limbs: zero up to
    /// 128 bits, `5 * n + 2` below the product and halves thresholds, `7 * n` below
    /// `t.gcdext_long`, and `10 * n` from there.
    pub(crate) const fn inv_mod_bound(n: usize, t: Thresholds) -> usize {
      if (Limb::BITS as usize).saturating_mul(n) <= 128 {
        0
      } else if n < smaller(t.karatsuba, t.division_halves.saturating_mul(2)) {
        n.saturating_mul(5).saturating_add(2)
      } else if n < t.gcdext_long {
        n.saturating_mul(7)
      } else {
        n.saturating_mul(10)
      }
    }

    /// Working arrays declared by `inv_mod` for a storage of `n` limbs: none up to 128 bits, six
    /// below the product and halves thresholds (`n >= 2` holds there, so `5 * n + 2 <= 6 * n`),
    /// seven below `THRESHOLDS.gcdext_long`, and ten from there.
    pub(crate) const fn inv_mod_arrays(n: usize) -> usize {
      if (Limb::BITS as usize).saturating_mul(n) <= 128 {
        0
      } else if n < smaller(THRESHOLDS.karatsuba, 2 * THRESHOLDS.division_halves) {
        6
      } else if n < THRESHOLDS.gcdext_long {
        7
      } else {
        10
      }
    }

    /// Runs half-GCD and Lehmer's Euclidean cosequence loop on `a` (`lm` significant limbs,
    /// `a[lm] == 0`) and `b` (`<= lm` limbs, nonzero), with `s0` (`lm` limbs, zeroed) and `s1`
    /// (`lm` limbs, set to `1`), leaving the unsigned cofactor in `s0` and returning `Some(odd)`
    /// when `gcd(a, b) == 1` (`odd == true` when `s0` is already positive modulo the modulus,
    /// `false` when the inverse is `modulus - s0`), or `None` when `gcd(a, b) != 1`.
    pub(crate) const fn lehmer_invert(
      s0: &mut [Limb],
      s1: &mut [Limb],
      a: &mut [Limb],
      b: &mut [Limb],
      step_work: &mut [Limb],
      t: Thresholds,
    ) -> Option<bool> {
      let lm = s0.len();
      let mut an = lm;
      let mut bn = slice_significant(b);
      let mut odd = false;
      let mut first_hgcd = true;

      while bn > 0 {
        if an >= t.gcdext_long {
          let p = if first_hgcd { an / 2 } else { an / 3 };
          first_hgcd = false;
          let m = an - p;
          let s_sub = m / 2 + 1;
          if bn > p + s_sub {
            let (mut mat, hgcd_ws) = init_hgcd_matrix(step_work, m);
            let nn_hgcd = hgcd(
              part_mut(a, p, m),
              part_mut(b, p, m),
              &mut mat,
              hgcd_ws,
              t,
            );
            if nn_hgcd > 0 {
              let nn_adj = hgcd_adjust(
                &mat,
                nn_hgcd,
                a.split_at_mut(an).0,
                b.split_at_mut(an).0,
                p,
                hgcd_ws,
                t,
              );
              an = slice_significant(a.split_at(nn_adj).0);
              bn = slice_significant(b.split_at(nn_adj).0);
              apply_matrix_cosequence(s0, s1, &mat, hgcd_ws, t);
              let swap_slots = match cmp_slices(a.split_at(an).0, b.split_at(bn).0) {
                Ordering::Greater => false,
                Ordering::Less => true,
                Ordering::Equal => matrix_col0_gt_col1(&mat),
              };
              if swap_slots {
                let top_len = larger(an, bn);
                let mut k = 0;
                while k < top_len {
                  let ai = if k < an { a[k] } else { 0 };
                  let bi = if k < bn { b[k] } else { 0 };
                  a[k] = bi;
                  b[k] = ai;
                  k += 1;
                }
                (an, bn) = (bn, an);
                let mut k = 0;
                while k < lm {
                  (s0[k], s1[k]) = (s1[k], s0[k]);
                  k += 1;
                }
                odd = !odd;
              }
              continue;
            }
          }
          let qn_max = an - bn + 1;
          let (qp, div_rest) = step_work.split_at_mut(qn_max);
          let qn;
          (an, bn, qn) = div_rem_step_into_qp(qp, a, an, b, bn, div_rest, t);
          let sn = slice_significant(s1);
          if sn == 0 {
            let mut k = 0;
            while k < lm {
              (s0[k], s1[k]) = (s1[k], s0[k]);
              k += 1;
            }
          } else {
            debug_assert!(qn + sn <= lm + 1, "cosequence product exceeds lm + 1 limbs");
            let (prod, mul_scratch) = div_rest.split_at_mut(qn + sn);
            multiply(prod, qp.split_at(qn).0, s1.split_at(sn).0, mul_scratch, t);
            if qn + sn == lm + 1 {
              debug_assert!(prod[lm] == 0, "cosequence product overflowed lm limbs");
            }
            let prod_len = smaller(qn + sn, lm);
            let carry = add_assign(s0, prod.split_at(prod_len).0);
            debug_assert!(!carry, "cosequence addition overflowed lm limbs");
            let mut k = 0;
            while k < lm {
              (s0[k], s1[k]) = (s1[k], s0[k]);
              k += 1;
            }
          }
          odd = !odd;
          continue;
        }

        let top_a = Limb::BITS * (an as u32 - 1) + (Limb::BITS - 1 - a[an - 1].leading_zeros());
        let m = if top_a < 128 {
          simulate(
            slice_to_u128(a.split_at(an).0),
            slice_to_u128(b.split_at(bn).0),
            true,
          )
        } else {
          let offset = top_a - 127;
          simulate(
            window(a.split_at(an).0, offset),
            window(b.split_at(bn).0, offset),
            false,
          )
        };
        if m.steps > 0 {
          let mut k = bn;
          while k < an {
            b[k] = 0;
            k += 1;
          }
          let step_even = m.steps & 1 == 0;
          apply_matrix(a.split_at_mut(an).0, b.split_at_mut(an).0, m, step_even);
          let prev_len = an;
          an = slice_significant(a.split_at(prev_len).0);
          bn = slice_significant(b.split_at(prev_len).0);
          apply_cosequence(s0, s1, m);
          if !step_even {
            odd = !odd;
          }
          if bn > 0 && matches!(cmp_slices(a.split_at(an).0, b.split_at(bn).0), Ordering::Less) {
            let mut k = 0;
            while k < bn {
              let ai = if k < an { a[k] } else { 0 };
              a[k] = b[k];
              b[k] = ai;
              k += 1;
            }
            (an, bn) = (bn, an);
            let mut k = 0;
            while k < lm {
              (s0[k], s1[k]) = (s1[k], s0[k]);
              k += 1;
            }
            odd = !odd;
          }
        } else {
          let qn_max = an - bn + 1;
          let (qp, div_rest) = step_work.split_at_mut(qn_max);
          let qn;
          (an, bn, qn) = div_rem_step_into_qp(qp, a, an, b, bn, div_rest, t);
          let sn = slice_significant(s1);
          if sn == 0 {
            let mut k = 0;
            while k < lm {
              (s0[k], s1[k]) = (s1[k], s0[k]);
              k += 1;
            }
          } else {
            debug_assert!(qn + sn <= lm + 1, "cosequence product exceeds lm + 1 limbs");
            let (prod, mul_scratch) = div_rest.split_at_mut(qn + sn);
            multiply(prod, qp.split_at(qn).0, s1.split_at(sn).0, mul_scratch, t);
            if qn + sn == lm + 1 {
              debug_assert!(prod[lm] == 0, "cosequence product overflowed lm limbs");
            }
            let prod_len = smaller(qn + sn, lm);
            let carry = add_assign(s0, prod.split_at(prod_len).0);
            debug_assert!(!carry, "cosequence addition overflowed lm limbs");
            let mut k = 0;
            while k < lm {
              (s0[k], s1[k]) = (s1[k], s0[k]);
              k += 1;
            }
          }
          odd = !odd;
        }
      }

      if an == 1 && a[0] == 1 {
        Some(odd)
      } else {
        None
      }
    }

    /// Multiplicative inverse of `value` modulo `modulus` (`modulus > 1`, `value > 0`), computed
    /// in the return array `s0` and `work` of at least `inv_mod_need(lv, lm, t)` limbs: reduces
    /// `value` modulo `modulus`, then runs Lehmer's Euclidean loop on `(modulus, value % modulus)`
    /// tracking the cosequence of `value`.
    const fn inv_mod_in<const N: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
      work: &mut [Limb],
      t: Thresholds,
    ) -> Option<[Limb; N]> {
      let (lv, lm) = (significant_limbs(value), significant_limbs(modulus));
      debug_assert!(
        lv >= 1 && lm >= 1 && work.len() >= inv_mod_need(lv, lm, t),
        "the working space is short"
      );
      let mut s0 = [0; N];
      residue_into(
        s0.split_at_mut(lm).0,
        value.split_at(lv).0,
        modulus.split_at(lm).0,
        work,
        t,
      );
      let bn = slice_significant(s0.split_at(lm).0);
      if bn == 0 {
        return None;
      }
      let (s1, rest) = work.split_at_mut(lm);
      let (a, rest) = rest.split_at_mut(lm + 1);
      let (b, step_work) = rest.split_at_mut(lm);
      let mut i = 0;
      while i < bn {
        b[i] = s0[i];
        s0[i] = 0;
        i += 1;
      }
      while i < lm {
        b[i] = 0;
        i += 1;
      }
      s1[0] = 1;
      let mut i = 1;
      while i < lm {
        s1[i] = 0;
        i += 1;
      }
      let mut i = 0;
      while i < lm {
        a[i] = modulus[i];
        i += 1;
      }
      a[lm] = 0;
      let odd = match lehmer_invert(s0.split_at_mut(lm).0, s1, a, b, step_work, t) {
        Some(odd) => odd,
        None => return None,
      };
      if !odd {
        let borrow = rsub_assign(s0.split_at_mut(lm).0, modulus.split_at(lm).0);
        debug_assert!(!borrow, "cosequence exceeded modulus");
      }
      Some(s0)
    }

    /// `inv_mod_in` with `K` arrays of the storage as its working space, or with the local buffer
    /// for short operands of a wide storage.
    const fn inv_mod_on<const N: usize, const K: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
    ) -> Option<[Limb; N]> {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } {
        let (lv, lm) = (significant_limbs(value), significant_limbs(modulus));
        let need = inv_mod_need(lv, lm, THRESHOLDS);
        if need <= LOCAL_LIMBS {
          let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
          return inv_mod_in(value, modulus, local.split_at_mut(need).0, THRESHOLDS);
        }
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      inv_mod_in(value, modulus, work.as_flattened_mut(), THRESHOLDS)
    }

    /// Multiplicative inverse of `value` modulo `modulus`: `None` if `modulus` is zero,
    /// `Some(None)` if `gcd(value, modulus) != 1`, and `Some(Some(inverse))` otherwise (`Some(0)`
    /// when `modulus` is one).
    pub(crate) const fn inv_mod<const N: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
    ) -> Option<Option<[Limb; N]>> {
      let lm = significant_limbs(modulus);
      if lm == 0 {
        return None;
      }
      if is_one(modulus) {
        return Some(Some([0; N]));
      }
      let lv = significant_limbs(value);
      if lv == 0 {
        return Some(None);
      }
      if let ((v, true), (m, true)) = (low_u128(value, 0), low_u128(modulus, 0)) {
        return Some(inv_mod_u128(v, m));
      }
      const {
        assert!(inv_mod_bound(N, THRESHOLDS) <= inv_mod_arrays(N).saturating_mul(N))
      };
      Some(if const { inv_mod_arrays(N) == 10 } {
        inv_mod_on::<N, 10>(value, modulus)
      } else if const { inv_mod_arrays(N) == 7 } {
        inv_mod_on::<N, 7>(value, modulus)
      } else {
        inv_mod_on::<N, 6>(value, modulus)
      })
    }

    /// Multiplicative inverse of `value` modulo `modulus`, placing working space according to
    /// `place`.
    pub(crate) fn inv_mod_at<const N: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
      place: Work,
    ) -> Option<Option<[Limb; N]>> {
      let lm = significant_limbs(modulus);
      if lm == 0 {
        return None;
      }
      if is_one(modulus) {
        return Some(Some([0; N]));
      }
      let lv = significant_limbs(value);
      if lv == 0 {
        return Some(None);
      }
      if let ((v, true), (m, true)) = (low_u128(value, 0), low_u128(modulus, 0)) {
        return Some(inv_mod_u128(v, m));
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { spills(inv_mod_arrays(N), N) } {
        const {
          assert!(inv_mod_bound(N, THRESHOLDS) <= inv_mod_arrays(N).saturating_mul(N))
        };
        let need = inv_mod_need(lv, lm, THRESHOLDS);
        return Some(with_work(need, |work| {
          inv_mod_in(value, modulus, work, THRESHOLDS)
        }));
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      inv_mod(value, modulus)
    }

    /// Copies `src` into `dst` of equal length.
    #[inline]
    const fn copy_limbs(dst: &mut [Limb], src: &[Limb]) {
      debug_assert!(dst.len() == src.len(), "copy_limbs lengths differ");
      let mut i = 0;
      while i < dst.len() {
        dst[i] = src[i];
        i += 1;
      }
    }

    /// Bit index of the lowest set bit in `limbs`, or `None` if every limb is zero.
    const fn slice_lowest_one(limbs: &[Limb]) -> Option<u32> {
      let mut i = 0;
      while i < limbs.len() {
        if limbs[i] != 0 {
          return Some(i as u32 * Limb::BITS + limbs[i].trailing_zeros());
        }
        i += 1;
      }
      None
    }

    /// Returns `true` when the unsigned integer represented by `limbs` is at least `threshold`.
    const fn slice_ge_u32(limbs: &[Limb], threshold: u32) -> bool {
      let n = slice_significant(limbs);
      if Limb::BITS >= 32 {
        if n == 0 {
          threshold == 0
        } else if n > 1 {
          true
        } else {
          limbs[0] as u128 >= threshold as u128
        }
      } else {
        let cap = (32 / Limb::BITS) as usize;
        if n > cap {
          return true;
        }
        let mut val: u32 = 0;
        let mut i = 0;
        while i < n {
          val |= (limbs[i] as u32) << (Limb::BITS * i as u32);
          i += 1;
        }
        val >= threshold
      }
    }

    /// The window for an exponent of `bits` bits, 1 to 10: GMP's table of the bit lengths from
    /// which each wider window costs fewer multiplications (`mpn/generic/powm.c`).
    const fn window_bits(bits: u32) -> u32 {
      const STARTS: [u32; 9] = [7, 25, 81, 241, 673, 1793, 4609, 11521, 28161];
      let mut k = 0;
      while k < STARTS.len() && bits > STARTS[k] {
        k += 1;
      }
      k as u32 + 1
    }

    /// The window for an exponent of `bits` bits with a table of `entries` entries: GMP's, capped
    /// at what the table holds (`2^(window - 1) <= entries`).
    const fn window_width(bits: u32, entries: usize) -> u32 {
      let mut window = window_bits(bits);
      while window > 1 && (1usize << (window - 1)) > entries {
        window -= 1;
      }
      window
    }

    /// The arrays of the window table at `n` limbs for a byte budget of `budget`, a power of two
    /// from 1 to 64: `1` at no limbs (guarding the division by zero), and otherwise the entries
    /// `2^(w - 1)` for an exponent of the storage's own width, capped at what `budget` holds.
    const fn table_arrays_for(n: usize, budget: usize) -> usize {
      if n == 0 {
        return 1;
      }
      let width_bits = if n > (u32::MAX / Limb::BITS) as usize {
        u32::MAX
      } else {
        Limb::BITS * n as u32
      };
      let wanted: usize = 1usize << (window_bits(width_bits) - 1);
      let fit = budget / n.saturating_mul(LIMB_BYTES);
      let mut arrays: usize = 64;
      while arrays > 1 && (arrays > wanted || arrays > fit) {
        arrays /= 2;
      }
      arrays
    }

    /// The arrays of the stack window table at `n` limbs under `TABLE_BUDGET`.
    pub(crate) const fn table_arrays(n: usize) -> usize {
      table_arrays_for(n, $crate::TABLE_BUDGET)
    }

    /// The maximum table limbs on the heap for a byte budget of `budget` (`16 * budget` bytes,
    /// computed without overflowing narrow `usize`).
    #[cfg(any(test, feature = "std", feature = "alloc"))]
    pub(crate) const fn heap_table_limbs(budget: usize) -> usize {
      let q = budget / LIMB_BYTES;
      let rem = budget - q * LIMB_BYTES;
      q.saturating_mul(16).saturating_add((rem * 16) / LIMB_BYTES)
    }

    /// The window width for an exponent of `exp_bits` bits, a modulus of `mod_limbs` significant
    /// limbs, and a table capacity of `table_cap_limbs` limbs.
    const fn window_for_limbs(exp_bits: u32, mod_limbs: usize, table_cap_limbs: usize) -> u32 {
      if mod_limbs == 0 {
        1
      } else {
        window_width(exp_bits, table_cap_limbs / mod_limbs)
      }
    }

    /// The window width on the heap for an exponent of `exp_bits` bits, a modulus of `mod_limbs`
    /// significant limbs, and a byte budget of `budget` (capped at `16 * budget` bytes).
    #[cfg(test)]
    const fn heap_window(exp_bits: u32, mod_limbs: usize, budget: usize) -> u32 {
      window_for_limbs(exp_bits, mod_limbs, heap_table_limbs(budget))
    }

    /// The number of bits of the value of `limbs`, up to its highest one.
    const fn bit_length(limbs: &[Limb]) -> u32 {
      let mut i = limbs.len();
      while i > 0 {
        i -= 1;
        if limbs[i] != 0 {
          return i as u32 * Limb::BITS + (Limb::BITS - limbs[i].leading_zeros());
        }
      }
      0
    }

    /// The bit of `exp` at `index`.
    #[inline]
    const fn exp_bit(exp: &[Limb], index: u32) -> bool {
      ((exp[(index / Limb::BITS) as usize] >> (index % Limb::BITS)) & 1) == 1
    }

    /// The `count` bits of `exp` from index `low` up, at most 10, as an integer.
    const fn exp_bits(exp: &[Limb], low: u32, count: u32) -> u32 {
      let mut value = 0;
      let mut i = count;
      while i > 0 {
        i -= 1;
        value = (value << 1) | exp_bit(exp, low + i) as u32;
      }
      value
    }

    /// The next step of a left-to-right sliding window over the bits of `exp` below index `top`,
    /// at most `window` bits wide: the squarings, one for each zero above the next one and one for
    /// each bit of the window; the window's odd value `v` as the entry `v >> 1` of the table of
    /// odd powers, if a one remains; and the index below the bits that the step takes.
    const fn window_step(exp: &[Limb], mut top: u32, window: u32) -> (u32, Option<usize>, u32) {
      let mut squarings = 0;
      while top > 0 && !exp_bit(exp, top - 1) {
        squarings += 1;
        top -= 1;
      }
      if top == 0 {
        return (squarings, None, 0);
      }
      let width = if top < window { top } else { window };
      let mut low = top - width;
      let mut bits = exp_bits(exp, low, width);
      // The window ends in its lowest one: the zeros below it are the next step's squarings.
      let zeros = bits.trailing_zeros();
      bits >>= zeros;
      low += zeros;
      (squarings + (top - low), Some((bits >> 1) as usize), low)
    }

    /// The odd modulus of a Montgomery power with what its reduction reads, for `R = 2^(B * n)`
    /// and the modulus's `n` limbs.
    #[derive(Clone, Copy)]
    struct Montgomery<'a> {
      modulus: &'a [Limb],
      inverse: &'a [Limb],
      limb_inverse: Limb,
      thresholds: Thresholds,
    }

    /// `t / R` modulo the modulus, into `out`, for `t` of `2 * n` limbs below `modulus * R`: by
    /// rows of one limb below `whole_inverse`, and from it by the whole inverse (GMP's subtractive
    /// `redc_n`). `rest` holds `q * m` (`2 * n` limbs) and the products' scratch when `n` is at
    /// least `whole_inverse`.
    const fn montgomery_reduce(
      out: &mut [Limb],
      t: &mut [Limb],
      ctx: Montgomery<'_>,
      rest: &mut [Limb],
    ) {
      let n = out.len();
      let bits = n as u32 * Limb::BITS;
      if n < ctx.thresholds.whole_inverse {
        let over = montgomery_rows(t, ctx.modulus, ctx.limb_inverse, bits);
        montgomery_finish(out, t, over, ctx.modulus, bits);
        return;
      }
      let (qm, scratch) = rest.split_at_mut(2 * n);
      let (low, high) = t.split_at_mut(n);
      {
        let (q, _) = qm.split_at_mut(n);
        low_product(q, low, ctx.inverse, scratch, ctx.thresholds);
        copy_limbs(low, q);
      }
      multiply(qm, low, ctx.modulus, scratch, ctx.thresholds);
      copy_limbs(out, high);
      if sub_assign(out, qm.split_at(n).1) {
        let carry = add_n(out, ctx.modulus);
        debug_assert!(carry, "the modulus added back cancels the borrow");
      }
    }

    /// `acc * factor / R` modulo the modulus, into `acc`: below the Karatsuba threshold by CIOS
    /// into `work[..n]`, and from it by `multiply` into `work[..2 * n]` followed by
    /// `montgomery_reduce`.
    const fn montgomery_mul(
      acc: &mut [Limb],
      factor: &[Limb],
      ctx: Montgomery<'_>,
      work: &mut [Limb],
    ) {
      let n = acc.len();
      if n < ctx.thresholds.karatsuba {
        let (out, _) = work.split_at_mut(n);
        montgomery_cios(
          out,
          acc,
          factor,
          ctx.modulus,
          ctx.limb_inverse,
          n as u32 * Limb::BITS,
        );
        copy_limbs(acc, out);
      } else {
        let (t, rest) = work.split_at_mut(2 * n);
        multiply(t, acc, factor, rest, ctx.thresholds);
        montgomery_reduce(acc, t, ctx, rest);
      }
    }

    /// `acc^2 / R` modulo the modulus, into `acc`: `square` into `work[..2 * n]` followed by
    /// `montgomery_reduce`.
    const fn montgomery_square(acc: &mut [Limb], ctx: Montgomery<'_>, work: &mut [Limb]) {
      let n = acc.len();
      let (t, rest) = work.split_at_mut(2 * n);
      square(t, acc, rest, ctx.thresholds);
      montgomery_reduce(acc, t, ctx, rest);
    }

    /// Exact limbs of working space that `power_odd_region` touches for a base of `bn` limbs, an
    /// exponent of `exp_bits` bits (`>= 2`), an odd modulus of `n` limbs (`>= 1`), and a table
    /// capacity of `table_cap_limbs` limbs.
    const fn power_odd_need(
      bn: usize,
      exp_bits: u32,
      n: usize,
      table_cap_limbs: usize,
      t: Thresholds,
    ) -> usize {
      let inv_len = if n >= t.whole_inverse { n } else { 0 };
      let inv_init = if n >= t.whole_inverse {
        n + invert_odd_scratch(n, t)
      } else {
        0
      };
      let w = window_for_limbs(exp_bits, n, table_cap_limbs);
      let table_len = (1usize << (w - 1)).saturating_mul(n);
      let base_red = if n >= 2 && bn >= n {
        rem_slice_need(bn, n, t)
      } else {
        0
      };
      let to_mont = rem_wide_2mn_upto(n, t);
      let step = if n >= t.whole_inverse {
        4 * n
          + larger(
            low_product_need(n, t),
            larger(multiply_need(n, n, t), square_need(n, t)),
          )
      } else {
        let mul_s = if n < t.karatsuba {
          0
        } else {
          multiply_need(n, n, t)
        };
        2 * n + larger(square_need(n, t), mul_s)
      };
      inv_len + larger(inv_init, table_len + larger(base_red, larger(to_mont, step)))
    }

    /// `base^exp` modulo the odd trimmed `odd_mod` (`> 1`), into `acc` (of length `odd_mod.len()`),
    /// by Montgomery's reduction with `R = 2^(B * n)` and a left-to-right sliding window over odd
    /// powers in `work`. Requires `bit_length(exp) >= 2`.
    const fn power_odd_region(
      acc: &mut [Limb],
      base: &[Limb],
      exp: &[Limb],
      odd_mod: &[Limb],
      table_cap_limbs: usize,
      work: &mut [Limb],
      t: Thresholds,
    ) {
      let n = odd_mod.len();
      let exp_bits = bit_length(exp);
      debug_assert!(
        n >= 1
          && acc.len() == n
          && exp_bits >= 2
          && work.len() >= power_odd_need(base.len(), exp_bits, n, table_cap_limbs, t),
        "the working space is short"
      );
      let inv_len = if n >= t.whole_inverse { n } else { 0 };
      let (inv_whole, after_inv) = work.split_at_mut(inv_len);
      if n >= t.whole_inverse {
        let (e_buf, inv_sc) = after_inv.split_at_mut(n);
        invert_odd(inv_whole, odd_mod, e_buf, inv_sc, t);
      }
      let w = window_for_limbs(exp_bits, n, table_cap_limbs);
      let entries = 1usize << (w - 1);
      let (table, step_work) = after_inv.split_at_mut(entries * n);
      residue_into(acc, base, odd_mod, step_work, t);
      let rn = slice_significant(acc);
      if rn == 0 {
        return;
      }
      let mut i = 0;
      while i < n {
        step_work[i] = 0;
        i += 1;
      }
      let mut j = 0;
      while j < rn {
        step_work[n + j] = acc[j];
        j += 1;
      }
      rem_wide_in(table.split_at_mut(n).0, step_work, n + rn, odd_mod, t);
      let ctx = Montgomery {
        modulus: odd_mod,
        inverse: inv_whole,
        limb_inverse: inverse_of_odd_limb(odd_mod[0]).wrapping_neg(),
        thresholds: t,
      };
      if w > 1 {
        copy_limbs(acc, table.split_at(n).0);
        montgomery_square(acc, ctx, step_work);
        let mut idx = 1;
        while idx < entries {
          let (done, rest_table) = table.split_at_mut(idx * n);
          let (entry, _) = rest_table.split_at_mut(n);
          copy_limbs(entry, done.split_at((idx - 1) * n).1);
          montgomery_mul(entry, acc, ctx, step_work);
          idx += 1;
        }
      }
      let (_, first, mut top) = window_step(exp, exp_bits, w);
      let first_idx = match first {
        Some(idx) => idx,
        None => unreachable!(),
      };
      copy_limbs(acc, part(table, first_idx * n, n));
      while top > 0 {
        let (squarings, entry, next) = window_step(exp, top, w);
        let mut s = 0;
        while s < squarings {
          montgomery_square(acc, ctx, step_work);
          s += 1;
        }
        if let Some(entry_idx) = entry {
          montgomery_mul(acc, part(table, entry_idx * n, n), ctx, step_work);
        }
        top = next;
      }
      let (t_buf, rest) = step_work.split_at_mut(2 * n);
      let (low, high) = t_buf.split_at_mut(n);
      copy_limbs(low, acc);
      let mut k = 0;
      while k < n {
        high[k] = 0;
        k += 1;
      }
      montgomery_reduce(acc, t_buf, ctx, rest);
    }

    /// `acc * factor` modulo `2^(B * acc.len())`, into `acc`, using `work` for the product and
    /// `low_product`'s scratch.
    const fn low_mul(acc: &mut [Limb], factor: &[Limb], thresholds: Thresholds, work: &mut [Limb]) {
      let n = acc.len();
      let (t, scratch) = work.split_at_mut(n);
      low_product(t, acc, factor, scratch, thresholds);
      copy_limbs(acc, t);
    }

    /// `acc^2` modulo `2^(B * acc.len())`, into `acc`, using `work` for the product and
    /// `low_product`'s scratch.
    const fn low_square(acc: &mut [Limb], thresholds: Thresholds, work: &mut [Limb]) {
      let n = acc.len();
      let (t, scratch) = work.split_at_mut(n);
      low_product(t, acc, acc, scratch, thresholds);
      copy_limbs(acc, t);
    }

    /// Exact limbs of working space that `power_two_region` touches for an exponent of `exp_bits`
    /// bits, `len_two = ceil(t_bits / B)` limbs, and a table capacity of `table_cap_limbs` limbs.
    pub(crate) const fn power_two_need(
      exp_bits: u32,
      len_two: usize,
      table_cap_limbs: usize,
      t: Thresholds,
    ) -> usize {
      let w = window_for_limbs(exp_bits, len_two, table_cap_limbs);
      let table_len = (1usize << (w - 1)).saturating_mul(len_two);
      table_len + len_two + low_product_need(len_two, t)
    }

    /// `base^exp` modulo `2^t_bits` (`t_bits >= 1`), into `out` (of length
    /// `ceil(t_bits / B)`), by a sliding window with low products and an overflow-free
    /// trailing-zero cutoff (`exp >= ceil(t_bits / z)`). Requires `bit_length(exp) >= 2`.
    const fn power_two_region(
      out: &mut [Limb],
      base: &[Limb],
      exp: &[Limb],
      t_bits: u32,
      table_cap_limbs: usize,
      work: &mut [Limb],
      t: Thresholds,
    ) {
      let len_two = t_bits.div_ceil(Limb::BITS) as usize;
      let exp_bits = bit_length(exp);
      debug_assert!(
        t_bits >= 1
          && out.len() == len_two
          && exp_bits >= 2
          && work.len() >= power_two_need(exp_bits, len_two, table_cap_limbs, t),
        "the working space is short"
      );
      match slice_lowest_one(base) {
        None => {
          let mut i = 0;
          while i < len_two {
            out[i] = 0;
            i += 1;
          }
          return;
        }
        Some(low_one) if low_one >= t_bits => {
          let mut i = 0;
          while i < len_two {
            out[i] = 0;
            i += 1;
          }
          return;
        }
        Some(low_one) if low_one > 0 => {
          let threshold = t_bits.div_ceil(low_one);
          if slice_ge_u32(exp, threshold) {
            let mut i = 0;
            while i < len_two {
              out[i] = 0;
              i += 1;
            }
            return;
          }
        }
        Some(_) => {}
      }
      let w = window_for_limbs(exp_bits, len_two, table_cap_limbs);
      let entries = 1usize << (w - 1);
      let (table, step_work) = work.split_at_mut(entries * len_two);
      let mut i = 0;
      while i < len_two {
        table[i] = if i < base.len() { base[i] } else { 0 };
        i += 1;
      }
      let rem_bits = t_bits % Limb::BITS;
      if rem_bits != 0 {
        table[len_two - 1] &= ((1 as Limb) << rem_bits) - 1;
      }
      if w > 1 {
        copy_limbs(out, table.split_at(len_two).0);
        low_square(out, t, step_work);
        let mut idx = 1;
        while idx < entries {
          let (done, rest_table) = table.split_at_mut(idx * len_two);
          let (entry, _) = rest_table.split_at_mut(len_two);
          copy_limbs(entry, done.split_at((idx - 1) * len_two).1);
          low_mul(entry, out, t, step_work);
          idx += 1;
        }
      }
      let (_, first, mut top) = window_step(exp, exp_bits, w);
      let first_idx = match first {
        Some(idx) => idx,
        None => unreachable!(),
      };
      copy_limbs(out, part(table, first_idx * len_two, len_two));
      while top > 0 {
        let (squarings, entry, next) = window_step(exp, top, w);
        let mut s = 0;
        while s < squarings {
          low_square(out, t, step_work);
          s += 1;
        }
        if let Some(entry_idx) = entry {
          low_mul(out, part(table, entry_idx * len_two, len_two), t, step_work);
        }
        top = next;
      }
      if rem_bits != 0 {
        out[len_two - 1] &= ((1 as Limb) << rem_bits) - 1;
      }
    }

    /// Exact limbs of working space that `pow_mod_in` touches for a nonzero base of `bn`
    /// significant limbs, an exponent of `exp_bits` bits (`>= 1`), a modulus above one of
    /// `mod_bits` bits (`>= 2`) with `t_bits` trailing zeros, and a table capacity of
    /// `table_cap_limbs` limbs.
    const fn pow_mod_need(
      bn: usize,
      exp_bits: u32,
      mod_bits: u32,
      t_bits: u32,
      table_cap_limbs: usize,
      t: Thresholds,
    ) -> usize {
      let mn = mod_bits.div_ceil(Limb::BITS) as usize;
      if exp_bits == 1 {
        return rem_slice_need(bn, mn, t);
      }
      if exp_bits == 2 {
        let base_div = if mn >= 2 && bn >= mn {
          rem_slice_need(bn, mn, t)
        } else {
          0
        };
        let sq_phase = 2 * mn + square_need_upto(mn, t);
        let mul_phase = 2 * mn + mul_bal_need_upto(mn, t);
        let rem_phase = rem_wide_2mn_upto(mn, t);
        return mn + larger(larger(base_div, sq_phase), larger(mul_phase, rem_phase));
      }
      if t_bits == 0 {
        return power_odd_need(bn, exp_bits, mn, table_cap_limbs, t);
      }
      let len_two = t_bits.div_ceil(Limb::BITS) as usize;
      if mod_bits == t_bits + 1 {
        return power_two_need(exp_bits, len_two, table_cap_limbs, t);
      }
      let n_odd = (mod_bits - t_bits).div_ceil(Limb::BITS) as usize;
      n_odd
        + len_two
        + larger(
          power_two_need(exp_bits, len_two, table_cap_limbs, t),
          larger(
            power_odd_need(bn, exp_bits, n_odd, table_cap_limbs, t),
            crt_combine_need(n_odd, len_two, t),
          ),
        )
    }

    /// Exact limbs of working space that `crt_recombine` touches past its two residues for an
    /// odd part of `n_odd` limbs and a power-of-two part of `len_two` limbs.
    pub(crate) const fn crt_combine_need(
      n_odd: usize,
      len_two: usize,
      t: Thresholds,
    ) -> usize {
      if len_two == 1 {
        0
      } else {
        3 * len_two
          + larger(
            larger(invert_odd_scratch(len_two, t), low_product_need(len_two, t)),
            n_odd + len_two + multiply_need_upto(n_odd, len_two, t),
          )
      }
    }

    /// Closed-form bound on `pow_mod_need` for any operands of a storage of `n` limbs under
    /// `table_arrays(n)` table arrays: zero at no limbs, `(K + 5) * n` below `t.karatsuba` and
    /// `t.division_halves`, `(K + 6) * n` below `t.division_halves`, `(K + 8) * n` below
    /// `t.whole_inverse`, and `(K + 10) * n` from there. Saturates on overflow.
    pub(crate) const fn pow_mod_bound(n: usize, t: Thresholds) -> usize {
      if n == 0 {
        return 0;
      }
      let k = table_arrays(n);
      if n < smaller(t.karatsuba, t.division_halves) {
        n.saturating_mul(k.saturating_add(5))
      } else if n < t.division_halves {
        n.saturating_mul(k.saturating_add(6))
      } else if n < t.whole_inverse {
        n.saturating_mul(k.saturating_add(8))
      } else {
        n.saturating_mul(k.saturating_add(10))
      }
    }

    /// Working arrays declared by `pow_mod` for a storage of `n` limbs: none at no limbs, and
    /// `table_arrays(n) + 10` otherwise.
    pub(crate) const fn pow_mod_arrays(n: usize) -> usize {
      if n == 0 {
        0
      } else {
        table_arrays(n) + 10
      }
    }

    /// Combines `out_mn[..n_odd]` (`power mod odd_mod`) and `r2` (`power mod 2^t_bits`) into
    /// `out_mn` (`power mod (odd_mod * 2^t_bits)`).
    pub(crate) const fn crt_recombine(
      out_mn: &mut [Limb],
      odd_mod: &[Limb],
      r2: &mut [Limb],
      t_bits: u32,
      rest: &mut [Limb],
      t: Thresholds,
    ) {
      let mn = out_mn.len();
      let n_odd = odd_mod.len();
      let len_two = r2.len();
      let common = smaller(len_two, n_odd);
      let _ = sub_assign(r2, out_mn.split_at(common).0);
      let rem_bits = t_bits % Limb::BITS;
      if rem_bits != 0 {
        r2[len_two - 1] &= ((1 as Limb) << rem_bits) - 1;
      }
      if slice_significant(r2) == 0 {
        return;
      }
      if len_two == 1 {
        let inv0 = inverse_of_odd_limb(odd_mod[0]);
        let mut x0 = r2[0].wrapping_mul(inv0);
        if rem_bits != 0 {
          x0 &= ((1 as Limb) << rem_bits) - 1;
        }
        if x0 != 0 {
          let carry = mul_limb_add(out_mn.split_at_mut(n_odd).0, odd_mod, x0);
          if carry != 0 {
            debug_assert!(n_odd < mn, "CRT limb carry exceeded modulus");
            out_mn[n_odd] = carry;
          }
        }
        return;
      }
      let (odd_pad, after_pad) = rest.split_at_mut(len_two);
      let (inv_buf, after_inv) = after_pad.split_at_mut(len_two);
      let (x_buf, sc) = after_inv.split_at_mut(len_two);
      let mut i = 0;
      while i < common {
        odd_pad[i] = odd_mod[i];
        i += 1;
      }
      while i < len_two {
        odd_pad[i] = 0;
        i += 1;
      }
      invert_odd(inv_buf, odd_pad, x_buf, sc, t);
      low_product(x_buf, r2, inv_buf, sc, t);
      if rem_bits != 0 {
        x_buf[len_two - 1] &= ((1 as Limb) << rem_bits) - 1;
      }
      let xn = slice_significant(x_buf);
      if xn > 0 {
        let (prod, mul_sc) = sc.split_at_mut(n_odd + xn);
        multiply(prod, odd_mod, x_buf.split_at(xn).0, mul_sc, t);
        if n_odd + xn > mn {
          debug_assert!(prod[mn] == 0, "CRT product exceeded modulus");
        }
        let plen = smaller(n_odd + xn, mn);
        let carry = add_assign(out_mn, prod.split_at(plen).0);
        debug_assert!(!carry, "CRT sum overflowed modulus limbs");
      }
    }

    /// `base^exp` modulo `modulus` (`modulus > 1`, `base > 0`, `exp > 0`), computed in `out` and
    /// `work` of at least `pow_mod_need` limbs: direct products for 1-bit and 2-bit exponents,
    /// windowed Montgomery reduction for odd moduli, windowed low products for pure powers of two,
    /// and Chinese Remainder Theorem recombination over `odd * 2^t` for composite even moduli.
    const fn pow_mod_in<const N: usize>(
      base: &[Limb; N],
      exp: &[Limb; N],
      modulus: &[Limb; N],
      table_cap_limbs: usize,
      work: &mut [Limb],
      t: Thresholds,
    ) -> [Limb; N] {
      let (bn, en, mn) = (
        significant_limbs(base),
        significant_limbs(exp),
        significant_limbs(modulus),
      );
      let exp_bits = bit_length(exp.split_at(en).0);
      let mod_bits = bit_length(modulus.split_at(mn).0);
      let t_bits = match lowest_one(modulus) {
        Some(z) => z,
        None => 0,
      };
      debug_assert!(
        bn >= 1
          && exp_bits >= 1
          && mod_bits >= 2
          && work.len() >= pow_mod_need(bn, exp_bits, mod_bits, t_bits, table_cap_limbs, t),
        "the working space is short"
      );
      let mut out = [0; N];
      if exp_bits == 1 {
        residue_into(
          out.split_at_mut(mn).0,
          base.split_at(bn).0,
          modulus.split_at(mn).0,
          work,
          t,
        );
        return out;
      }
      if exp_bits == 2 {
        let (b_red, rest) = work.split_at_mut(mn);
        residue_into(b_red, base.split_at(bn).0, modulus.split_at(mn).0, rest, t);
        let rn = slice_significant(b_red);
        if rn == 0 {
          return out;
        }
        if rn == 1 && b_red[0] == 1 {
          out[0] = 1;
          return out;
        }
        let (sq, sq_sc) = rest.split_at_mut(2 * rn);
        square(sq, b_red.split_at(rn).0, sq_sc, t);
        rem_wide_in(
          out.split_at_mut(mn).0,
          rest,
          2 * rn,
          modulus.split_at(mn).0,
          t,
        );
        if (exp[0] & 1) == 0 {
          return out;
        }
        let sn = slice_significant(out.split_at(mn).0);
        if sn == 0 {
          return out;
        }
        let (prod, mul_sc) = rest.split_at_mut(sn + rn);
        multiply(prod, out.split_at(sn).0, b_red.split_at(rn).0, mul_sc, t);
        rem_wide_in(
          out.split_at_mut(mn).0,
          rest,
          sn + rn,
          modulus.split_at(mn).0,
          t,
        );
        return out;
      }
      if t_bits == 0 {
        power_odd_region(
          out.split_at_mut(mn).0,
          base.split_at(bn).0,
          exp.split_at(en).0,
          modulus.split_at(mn).0,
          table_cap_limbs,
          work,
          t,
        );
        return out;
      }
      let len_two = t_bits.div_ceil(Limb::BITS) as usize;
      if mod_bits == t_bits + 1 {
        power_two_region(
          out.split_at_mut(len_two).0,
          base.split_at(bn).0,
          exp.split_at(en).0,
          t_bits,
          table_cap_limbs,
          work,
          t,
        );
        return out;
      }
      let n_odd = (mod_bits - t_bits).div_ceil(Limb::BITS) as usize;
      let (odd_mod, after_odd) = work.split_at_mut(n_odd);
      let (r2, rest) = after_odd.split_at_mut(len_two);
      shift_right_padded(odd_mod, modulus.split_at(mn).0, t_bits);
      power_two_region(
        r2,
        base.split_at(bn).0,
        exp.split_at(en).0,
        t_bits,
        table_cap_limbs,
        rest,
        t,
      );
      power_odd_region(
        out.split_at_mut(n_odd).0,
        base.split_at(bn).0,
        exp.split_at(en).0,
        odd_mod,
        table_cap_limbs,
        rest,
        t,
      );
      crt_recombine(out.split_at_mut(mn).0, odd_mod, r2, t_bits, rest, t);
      out
    }

    /// `pow_mod_in` with `A = K + 10` arrays of the storage as its working space (`K` table
    /// arrays), or with the local buffer for short operands of a wide storage.
    const fn pow_mod_on<const N: usize, const A: usize>(
      base: &[Limb; N],
      exp: &[Limb; N],
      modulus: &[Limb; N],
      table_arrays_k: usize,
    ) -> [Limb; N] {
      let table_cap_limbs = table_arrays_k.saturating_mul(N);
      if const { A.saturating_mul(N) > LOCAL_LIMBS } {
        let (bn, en, mn) = (
          significant_limbs(base),
          significant_limbs(exp),
          significant_limbs(modulus),
        );
        let exp_bits = bit_length(exp.split_at(en).0);
        let mod_bits = bit_length(modulus.split_at(mn).0);
        let t_bits = match lowest_one(modulus) {
          Some(z) => z,
          None => 0,
        };
        let need = pow_mod_need(bn, exp_bits, mod_bits, t_bits, table_cap_limbs, THRESHOLDS);
        if need <= LOCAL_LIMBS {
          let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
          return pow_mod_in(
            base,
            exp,
            modulus,
            table_cap_limbs,
            local.split_at_mut(need).0,
            THRESHOLDS,
          );
        }
      }
      let mut work: [[Limb; N]; A] = [[0; N]; A];
      pow_mod_in(
        base,
        exp,
        modulus,
        table_cap_limbs,
        work.as_flattened_mut(),
        THRESHOLDS,
      )
    }

    /// `base^exp` modulo `modulus`, or `None` if `modulus` is zero (`0` at `modulus == 1`, `1` at
    /// `exp == 0` when `modulus > 1`).
    pub(crate) const fn pow_mod<const N: usize>(
      base: &[Limb; N],
      exp: &[Limb; N],
      modulus: &[Limb; N],
    ) -> Option<[Limb; N]> {
      let mn = significant_limbs(modulus);
      if mn == 0 {
        return None;
      }
      if is_one(modulus) {
        return Some([0; N]);
      }
      let en = significant_limbs(exp);
      if en == 0 {
        return Some(one());
      }
      let bn = significant_limbs(base);
      if bn == 0 {
        return Some([0; N]);
      }
      if is_one(base) {
        return Some(one());
      }
      if en == 1
        && exp[0] == 1
        && !rem_slice_takes_work(base.split_at(bn).0, modulus.split_at(mn).0)
      {
        let mut out = [0; N];
        residue_into(
          out.split_at_mut(mn).0,
          base.split_at(bn).0,
          modulus.split_at(mn).0,
          &mut [],
          THRESHOLDS,
        );
        return Some(out);
      }
      const {
        assert!(pow_mod_bound(N, THRESHOLDS) <= pow_mod_arrays(N).saturating_mul(N))
      };
      Some(if const { table_arrays(N) == 64 } {
        pow_mod_on::<N, 74>(base, exp, modulus, 64)
      } else if const { table_arrays(N) == 32 } {
        pow_mod_on::<N, 42>(base, exp, modulus, 32)
      } else if const { table_arrays(N) == 16 } {
        pow_mod_on::<N, 26>(base, exp, modulus, 16)
      } else if const { table_arrays(N) == 8 } {
        pow_mod_on::<N, 18>(base, exp, modulus, 8)
      } else if const { table_arrays(N) == 4 } {
        pow_mod_on::<N, 14>(base, exp, modulus, 4)
      } else if const { table_arrays(N) == 2 } {
        pow_mod_on::<N, 12>(base, exp, modulus, 2)
      } else {
        pow_mod_on::<N, 11>(base, exp, modulus, 1)
      })
    }

    /// `base^exp` modulo `modulus`, placing working space according to `place` (with the heap
    /// window table capped at `16 * TABLE_BUDGET` bytes).
    pub(crate) fn pow_mod_at<const N: usize>(
      base: &[Limb; N],
      exp: &[Limb; N],
      modulus: &[Limb; N],
      place: Work,
    ) -> Option<[Limb; N]> {
      let mn = significant_limbs(modulus);
      if mn == 0 {
        return None;
      }
      if is_one(modulus) {
        return Some([0; N]);
      }
      let en = significant_limbs(exp);
      if en == 0 {
        return Some(one());
      }
      let bn = significant_limbs(base);
      if bn == 0 {
        return Some([0; N]);
      }
      if is_one(base) {
        return Some(one());
      }
      if en == 1
        && exp[0] == 1
        && !rem_slice_takes_work(base.split_at(bn).0, modulus.split_at(mn).0)
      {
        let mut out = [0; N];
        residue_into(
          out.split_at_mut(mn).0,
          base.split_at(bn).0,
          modulus.split_at(mn).0,
          &mut [],
          THRESHOLDS,
        );
        return Some(out);
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { spills(pow_mod_arrays(N), N) } {
        const {
          assert!(pow_mod_bound(N, THRESHOLDS) <= pow_mod_arrays(N).saturating_mul(N))
        };
        let exp_bits = bit_length(exp.split_at(en).0);
        let mod_bits = bit_length(modulus.split_at(mn).0);
        let t_bits = match lowest_one(modulus) {
          Some(z) => z,
          None => 0,
        };
        let cap_limbs = const { heap_table_limbs($crate::TABLE_BUDGET) };
        let need = pow_mod_need(bn, exp_bits, mod_bits, t_bits, cap_limbs, THRESHOLDS);
        return Some(with_work(need, |work| {
          pow_mod_in(base, exp, modulus, cap_limbs, work, THRESHOLDS)
        }));
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      pow_mod(base, exp, modulus)
    }

    /// Virtual view of the unsigned magnitude of a two's-complement limb slice without copying its
    /// limbs: `neg` is whether the integer is negative, `first_nz` is the lowest nonzero limb
    /// index when `neg` (`0` otherwise), and `len` is the trimmed significant limb count of the
    /// magnitude.
    #[derive(Clone, Copy)]
    pub(crate) struct MagSlice<'a> {
      pub(crate) limbs: &'a [Limb],
      pub(crate) neg: bool,
      pub(crate) first_nz: usize,
      pub(crate) len: usize,
    }

    impl MagSlice<'_> {
      /// Limb `index` of the magnitude (`0` for `index >= self.len`).
      #[inline]
      pub(crate) const fn limb(self, index: usize) -> Limb {
        if index >= self.len {
          0
        } else if !self.neg {
          self.limbs[index]
        } else if index < self.first_nz {
          0
        } else if index == self.first_nz {
          self.limbs[index].wrapping_neg()
        } else {
          !self.limbs[index]
        }
      }

      /// Returns `true` when the magnitude is one.
      #[inline]
      pub(crate) const fn is_one(self) -> bool {
        self.len == 1 && self.limb(0) == 1
      }

      /// Number of bits of the magnitude up to its highest set bit (`0` for zero).
      pub(crate) const fn bit_length(self) -> u32 {
        if self.len == 0 {
          0
        } else {
          let top = self.limb(self.len - 1);
          (self.len - 1) as u32 * Limb::BITS + (Limb::BITS - top.leading_zeros())
        }
      }

      /// Bit `index` of the magnitude.
      #[inline]
      pub(crate) const fn bit(self, index: u32) -> bool {
        ((self.limb((index / Limb::BITS) as usize) >> (index % Limb::BITS)) & 1) == 1
      }

      /// Returns `true` when the magnitude is at least `threshold`.
      pub(crate) const fn ge_u32(self, threshold: u32) -> bool {
        if Limb::BITS >= 32 {
          if self.len == 0 {
            threshold == 0
          } else if self.len > 1 {
            true
          } else {
            self.limb(0) as u128 >= threshold as u128
          }
        } else {
          let cap = (32 / Limb::BITS) as usize;
          if self.len > cap {
            return true;
          }
          let mut val: u32 = 0;
          let mut i = 0;
          while i < self.len {
            val |= (self.limb(i) as u32) << (Limb::BITS * i as u32);
            i += 1;
          }
          val >= threshold
        }
      }

      /// Returns `true` when the magnitude fits in `u128`.
      #[inline]
      pub(crate) const fn fits_u128(self) -> bool {
        self.len <= (128 / Limb::BITS) as usize
      }

      /// Reads the magnitude into `u128` if it fits.
      pub(crate) const fn to_u128(self) -> Option<u128> {
        if !self.fits_u128() {
          return None;
        }
        let mut acc: u128 = 0;
        let mut i = 0;
        while i < self.len {
          let shift = (Limb::BITS * i as u32) & 127;
          acc |= (self.limb(i) as u128) << shift;
          i += 1;
        }
        Some(acc)
      }

      /// Writes the low `out.len()` limbs of the magnitude into `out`, zero-extending above `len`.
      pub(crate) const fn write_into(self, out: &mut [Limb]) {
        let mut i = 0;
        while i < out.len() {
          out[i] = self.limb(i);
          i += 1;
        }
      }

      /// Writes `self >> shift` into `out`, zero-extending above `self.len`.
      pub(crate) const fn shift_right_into(self, out: &mut [Limb], shift: u32) {
        let limb_shift = (shift / Limb::BITS) as usize;
        let bit_shift = shift % Limb::BITS;
        let mut i = 0;
        while i < out.len() {
          let src = i + limb_shift;
          let lo = self.limb(src);
          out[i] = if bit_shift == 0 {
            lo
          } else {
            let hi = self.limb(src + 1);
            (lo >> bit_shift) | (hi << (Limb::BITS - bit_shift))
          };
          i += 1;
        }
      }
    }

    /// Compares two virtual magnitudes `lhs` and `rhs`.
    pub(crate) const fn cmp_mag(lhs: MagSlice<'_>, rhs: MagSlice<'_>) -> Ordering {
      if lhs.len < rhs.len {
        return Ordering::Less;
      }
      if lhs.len > rhs.len {
        return Ordering::Greater;
      }
      let mut i = lhs.len;
      while i > 0 {
        i -= 1;
        let (a, b) = (lhs.limb(i), rhs.limb(i));
        if a < b {
          return Ordering::Less;
        }
        if a > b {
          return Ordering::Greater;
        }
      }
      Ordering::Equal
    }

    /// Returns `true` when `acc` (of length `rhs.len`) is strictly below `rhs`.
    pub(crate) const fn is_below_mag(acc: &[Limb], rhs: MagSlice<'_>) -> bool {
      let mut i = rhs.len;
      while i > 0 {
        i -= 1;
        let r = rhs.limb(i);
        if acc[i] != r {
          return acc[i] < r;
        }
      }
      false
    }

    /// `acc += rhs` over `acc.len()` limbs (`rhs.len <= acc.len()`); returns the carry out.
    pub(crate) const fn add_mag_assign(acc: &mut [Limb], rhs: MagSlice<'_>) -> bool {
      debug_assert!(rhs.len <= acc.len(), "addend longer than accumulator");
      let mut carry = false;
      let mut i = 0;
      while i < rhs.len {
        let (partial, first) = acc[i].overflowing_add(rhs.limb(i));
        let (limb, second) = partial.overflowing_add(carry as Limb);
        acc[i] = limb;
        carry = first || second;
        i += 1;
      }
      while i < acc.len() && carry {
        let (limb, next) = acc[i].overflowing_add(1);
        acc[i] = limb;
        carry = next;
        i += 1;
      }
      carry
    }

    /// `acc -= rhs` over `acc.len()` limbs (`rhs.len <= acc.len()`); returns the borrow out.
    pub(crate) const fn sub_mag_assign(acc: &mut [Limb], rhs: MagSlice<'_>) -> bool {
      debug_assert!(rhs.len <= acc.len(), "subtrahend longer than accumulator");
      let mut borrow = false;
      let mut i = 0;
      while i < rhs.len {
        let (partial, first) = acc[i].overflowing_sub(rhs.limb(i));
        let (limb, second) = partial.overflowing_sub(borrow as Limb);
        acc[i] = limb;
        borrow = first || second;
        i += 1;
      }
      while i < acc.len() && borrow {
        let (limb, next) = acc[i].overflowing_sub(1);
        acc[i] = limb;
        borrow = next;
        i += 1;
      }
      borrow
    }

    /// `acc = rhs - acc` over their common length `rhs.len`; returns the borrow out.
    pub(crate) const fn rsub_mag_assign(acc: &mut [Limb], rhs: MagSlice<'_>) -> bool {
      debug_assert!(acc.len() == rhs.len, "operands differ in length");
      let mut borrow = false;
      let mut i = 0;
      while i < rhs.len {
        let (partial, first) = rhs.limb(i).overflowing_sub(acc[i]);
        let (limb, second) = partial.overflowing_sub(borrow as Limb);
        acc[i] = limb;
        borrow = first || second;
        i += 1;
      }
      borrow
    }

    /// Remainder of `value` divided by a nonzero single limb `divisor`, without allocating space.
    const fn remainder_by_limb_mag(value: MagSlice<'_>, divisor: Limb) -> Limb {
      debug_assert!(divisor != 0, "attempt to divide by zero");
      let len = value.len;
      if len < RECIPROCAL_LIMBS {
        let mut remainder: Limb = 0;
        let mut i = len;
        if i > 0 {
          i -= 1;
          remainder = value.limb(i) % divisor;
        }
        while i > 0 {
          i -= 1;
          remainder = $div_rem_wide(remainder, value.limb(i), divisor).1;
        }
        return remainder;
      }
      let shift = divisor.leading_zeros();
      let d = divisor << shift;
      let v = $reciprocal(d);
      let mut remainder = if shift == 0 {
        0
      } else {
        value.limb(len - 1) >> (Limb::BITS - shift)
      };
      let mut i = len;
      while i > 0 {
        i -= 1;
        let mut limb = value.limb(i) << shift;
        if shift > 0 && i > 0 {
          limb |= value.limb(i - 1) >> (Limb::BITS - shift);
        }
        if remainder == 0 {
          remainder = if limb >= d { limb - d } else { limb };
        } else {
          remainder = div_2by1(remainder, limb, d, v).1;
        }
      }
      remainder >> shift
    }

    /// `(lhs * rhs) % divisor` for two magnitudes and a single-limb `divisor > 1`, without working
    /// space.
    pub(crate) const fn mul_rem_limb_mag(
      lhs: MagSlice<'_>,
      rhs: MagSlice<'_>,
      divisor: Limb,
    ) -> Limb {
      let l0 = if lhs.len == 0 {
        0
      } else if lhs.len == 1 && lhs.limb(0) < divisor {
        lhs.limb(0)
      } else {
        remainder_by_limb_mag(lhs, divisor)
      };
      let r0 = if rhs.len == 0 {
        0
      } else if rhs.len == 1 && rhs.limb(0) < divisor {
        rhs.limb(0)
      } else {
        remainder_by_limb_mag(rhs, divisor)
      };
      let (low, high) = $carrying_mul_add(l0, r0, 0, 0);
      if high == 0 {
        low % divisor
      } else {
        $div_rem_wide(high, low, divisor).1
      }
    }

    /// Subtracts `q * dp` from `np[..dp.len]`, returning the limb borrowed above `dp.len`.
    const fn submul_mag_limb(np: &mut [Limb], dp: MagSlice<'_>, q: Limb) -> Limb {
      let mut carry: Limb = 0;
      let mut i = 0;
      while i < dp.len {
        let (low, high) = $carrying_mul_add(q, dp.limb(i), carry, 0);
        let (difference, borrow) = np[i].overflowing_sub(low);
        np[i] = difference;
        carry = high + borrow as Limb;
        i += 1;
      }
      carry
    }

    /// Returns `true` when reducing `value` modulo `modulus` requires working space.
    pub(crate) const fn rem_mag_takes_work(
      value: MagSlice<'_>,
      modulus: MagSlice<'_>,
    ) -> bool {
      let (vn, mn) = (value.len, modulus.len);
      mn >= 2
        && (vn > mn
          || (vn == mn
            && modulus.limb(mn - 1).leading_zeros()
              >= value.limb(vn - 1).leading_zeros() + Limb::BITS / 2))
    }

    /// Writes `value % modulus` into `out` (`out.len() == modulus.len >= 1`), touching `work` only
    /// when `rem_mag_takes_work(value, modulus)` holds.
    pub(crate) const fn mag_rem_into(
      out: &mut [Limb],
      value: MagSlice<'_>,
      modulus: MagSlice<'_>,
      work: &mut [Limb],
      t: Thresholds,
    ) {
      let (vn, mn) = (value.len, modulus.len);
      debug_assert!(mn >= 1 && out.len() == mn, "invalid mag_rem_into lengths");
      if matches!(cmp_mag(value, modulus), Ordering::Less) {
        value.write_into(out);
        return;
      }
      if mn == 1 {
        out[0] = remainder_by_limb_mag(value, modulus.limb(0));
        return;
      }
      let vz = value.limb(vn - 1).leading_zeros();
      let mz = modulus.limb(mn - 1).leading_zeros();
      if vn == mn && mz < vz + Limb::BITS / 2 {
        value.write_into(out);
        if vz == mz {
          let borrow = sub_mag_assign(out, modulus);
          debug_assert!(!borrow, "same-bit-length remainder borrowed");
        } else {
          let est = top_bits(value.limb(vn - 1), value.limb(vn - 2), vz)
            / top_bits(modulus.limb(mn - 1), modulus.limb(mn - 2), vz);
          if submul_mag_limb(out, modulus, est) != 0 {
            let carry = add_mag_assign(out, modulus);
            debug_assert!(carry, "the add-back cancels the borrow");
          }
        }
        return;
      }
      debug_assert!(
        work.len() >= rem_slice_need(vn, mn, t),
        "the working space is short"
      );
      let (np, rest) = work.split_at_mut(vn + 1);
      let (dp, rest) = rest.split_at_mut(mn);
      modulus.write_into(dp);
      let shift = mz;
      if shift > 0 {
        let lost = shl_assign(dp, shift);
        debug_assert!(lost == 0, "normalization dropped divisor bits");
      }
      value.write_into(np.split_at_mut(vn).0);
      let top = if shift == 0 {
        0
      } else {
        shl_assign(np.split_at_mut(vn).0, shift)
      };
      np[vn] = top;
      let nn = if top != 0 { vn + 1 } else { vn };
      let (np, _) = np.split_at_mut(nn);
      let v = reciprocal_pair(dp[mn - 1], dp[mn - 2]);
      if mn >= t.division_halves && vn >= mn + t.division_halves {
        let qn = nn - mn;
        let (qp, scratch) = rest.split_at_mut(qn);
        let _ = divide_by_halves(qp, np, dp, v, scratch, t);
      } else {
        let _ = divide_schoolbook(np, dp, v);
      }
      let mut i = 0;
      while i < mn {
        let mut limb = np[i] >> shift;
        if shift > 0 && i + 1 < mn {
          limb |= np[i + 1] << (Limb::BITS - shift);
        }
        out[i] = limb;
        i += 1;
      }
    }

    /// Writes `value` (or `-value` when `negate != value.neg`) reduced into `0..modulus` into
    /// `out` (`out.len() == modulus.len >= 1`).
    pub(crate) const fn signed_residue_into(
      out: &mut [Limb],
      value: MagSlice<'_>,
      negate: bool,
      modulus: MagSlice<'_>,
      work: &mut [Limb],
      t: Thresholds,
    ) {
      mag_rem_into(out, value, modulus, work, t);
      if negate && slice_significant(out) > 0 {
        let borrow = rsub_mag_assign(out, modulus);
        debug_assert!(!borrow, "residue exceeded modulus");
      }
    }

    /// Reduces `work[..pn]` modulo nonzero `modulus` (`modulus.len >= 2`) in place, writing
    /// `modulus.len` limbs into `out`.
    pub(crate) const fn rem_wide_mag_in(
      out: &mut [Limb],
      work: &mut [Limb],
      pn: usize,
      modulus: MagSlice<'_>,
      t: Thresholds,
    ) {
      let mn = modulus.len;
      debug_assert!(
        mn >= 2 && out.len() == mn && work.len() >= pn,
        "invalid rem_wide_mag_in lengths"
      );
      let pn_sig = slice_significant(work.split_at(pn).0);
      if pn_sig < mn {
        let mut i = 0;
        while i < pn_sig {
          out[i] = work[i];
          i += 1;
        }
        while i < mn {
          out[i] = 0;
          i += 1;
        }
        return;
      }
      debug_assert!(
        work.len() >= rem_wide_total_need(pn_sig, mn, t),
        "the working space is short"
      );
      let (dividend, rest) = work.split_at_mut(pn_sig + 1);
      let (dp, after_dp) = rest.split_at_mut(mn);
      modulus.write_into(dp);
      let shift = dp[mn - 1].leading_zeros();
      if shift > 0 {
        let lost = shl_assign(dp, shift);
        debug_assert!(lost == 0, "normalization dropped divisor bits");
      }
      let top = if shift == 0 {
        0
      } else {
        shl_assign(dividend.split_at_mut(pn_sig).0, shift)
      };
      dividend[pn_sig] = top;
      let nn = if top != 0 { pn_sig + 1 } else { pn_sig };
      let (np, _) = dividend.split_at_mut(nn);
      let v = reciprocal_pair(dp[mn - 1], dp[mn - 2]);
      if mn >= t.division_halves && pn_sig >= mn + t.division_halves {
        let qn = nn - mn;
        let (qp, scratch) = after_dp.split_at_mut(qn);
        let _ = divide_by_halves(qp, np, dp, v, scratch, t);
      } else {
        let _ = divide_schoolbook(np, dp, v);
      }
      let mut i = 0;
      while i < mn {
        let mut limb = np[i] >> shift;
        if shift > 0 && i + 1 < mn {
          limb |= np[i + 1] << (Limb::BITS - shift);
        }
        out[i] = limb;
        i += 1;
      }
    }

    /// Monotone upper bound on `rem_slice_need(vn, mn, t)` across `1 <= vn <= max_vn`.
    pub(crate) const fn rem_slice_need_upto(
      max_vn: usize,
      mn: usize,
      t: Thresholds,
    ) -> usize {
      if mn < 2 || max_vn < mn {
        return 0;
      }
      let halves = if mn >= t.division_halves && max_vn >= mn + t.division_halves {
        (max_vn + 1 - mn)
          + larger(
            divide_halves_need_upto(mn, t),
            mn + multiply_need_upto(mn - 1, mn / 2, t),
          )
      } else {
        0
      };
      max_vn + 1 + mn + halves
    }

    /// Exact limbs of working space that `power_odd_mag` touches when `acc_mn` holds a reduced
    /// base of at most `max_bn` limbs (`0` when `acc_mn` is already below `odd_mod`).
    pub(crate) const fn power_odd_acc_need(
      max_bn: usize,
      exp_bits: u32,
      n: usize,
      table_cap_limbs: usize,
      t: Thresholds,
    ) -> usize {
      let inv_len = if n >= t.whole_inverse { n } else { 0 };
      let inv_init = if n >= t.whole_inverse {
        n + invert_odd_scratch(n, t)
      } else {
        0
      };
      let w = window_for_limbs(exp_bits, n, table_cap_limbs);
      let table_len = (1usize << (w - 1)).saturating_mul(n);
      let base_red = if n >= 2 && max_bn >= n {
        rem_slice_need_upto(max_bn, n, t)
      } else {
        0
      };
      let to_mont = rem_wide_2mn_upto(n, t);
      let step = if n >= t.whole_inverse {
        4 * n
          + larger(
            low_product_need(n, t),
            larger(multiply_need(n, n, t), square_need(n, t)),
          )
      } else {
        let mul_s = if n < t.karatsuba {
          0
        } else {
          multiply_need(n, n, t)
        };
        2 * n + larger(square_need(n, t), mul_s)
      };
      inv_len + larger(inv_init, table_len + larger(base_red, larger(to_mont, step)))
    }

    /// Next step of a left-to-right sliding window over `exp` below bit index `top`.
    const fn window_step_mag(
      exp: MagSlice<'_>,
      mut top: u32,
      window: u32,
    ) -> (u32, Option<usize>, u32) {
      let mut squarings = 0;
      while top > 0 && !exp.bit(top - 1) {
        squarings += 1;
        top -= 1;
      }
      if top == 0 {
        return (squarings, None, 0);
      }
      let width = if top < window { top } else { window };
      let mut low = top - width;
      let mut bits: u32 = 0;
      let mut i = width;
      while i > 0 {
        i -= 1;
        bits = (bits << 1) | exp.bit(low + i) as u32;
      }
      let zeros = bits.trailing_zeros();
      bits >>= zeros;
      low += zeros;
      (squarings + (top - low), Some((bits >> 1) as usize), low)
    }

    /// Reduces `acc_mn[..rn]` modulo `odd_mod` (`n <= acc_mn.len()` limbs) in place into
    /// `acc_mn[..n]`, clearing `acc_mn[n..rn]`.
    const fn reduce_acc_in_place(
      acc_mn: &mut [Limb],
      odd_mod: &[Limb],
      work: &mut [Limb],
      t: Thresholds,
    ) {
      let rn = slice_significant(acc_mn);
      let n = odd_mod.len();
      if matches!(cmp_slices(acc_mn.split_at(rn).0, odd_mod), Ordering::Less) {
        return;
      }
      if n == 1 {
        acc_mn[0] = remainder_by_limb(acc_mn.split_at(rn).0, odd_mod[0]);
        let mut i = 1;
        while i < rn {
          acc_mn[i] = 0;
          i += 1;
        }
        return;
      }
      let vz = acc_mn[rn - 1].leading_zeros();
      let mz = odd_mod[n - 1].leading_zeros();
      if rn == n && mz < vz + Limb::BITS / 2 {
        let acc_n = acc_mn.split_at_mut(n).0;
        if vz == mz {
          let borrow = sub_assign(acc_n, odd_mod);
          debug_assert!(!borrow, "same-bit-length remainder borrowed");
        } else {
          let est = top_bits(acc_n[n - 1], acc_n[n - 2], vz)
            / top_bits(odd_mod[n - 1], odd_mod[n - 2], vz);
          if submul_limb(acc_n, 0, odd_mod, n, est) != 0 {
            let carry = add_n(acc_n, odd_mod);
            debug_assert!(carry, "the add-back cancels the borrow");
          }
        }
        return;
      }
      let (np, rest) = work.split_at_mut(rn + 1);
      let (dp, rest) = rest.split_at_mut(n);
      let lost = shift_left_into(dp, odd_mod, n, mz);
      debug_assert!(lost == 0, "normalization dropped divisor bits");
      let top = shift_left_into(np, acc_mn.split_at(rn).0, rn, mz);
      np[rn] = top;
      let nn = if top != 0 { rn + 1 } else { rn };
      let (np, _) = np.split_at_mut(nn);
      let v = reciprocal_pair(dp[n - 1], dp[n - 2]);
      if n >= t.division_halves && rn >= n + t.division_halves {
        let qn = nn - n;
        let (qp, scratch) = rest.split_at_mut(qn);
        let _ = divide_by_halves(qp, np, dp, v, scratch, t);
      } else {
        let _ = divide_schoolbook(np, dp, v);
      }
      let mut i = 0;
      while i < n {
        let mut limb = np[i] >> mz;
        if mz > 0 && i + 1 < n {
          limb |= np[i + 1] << (Limb::BITS - mz);
        }
        acc_mn[i] = limb;
        i += 1;
      }
      while i < rn {
        acc_mn[i] = 0;
        i += 1;
      }
    }

    /// Raises the base initially stored in `acc_mn` (already `< odd_mod` when `!reduce_first`, or
    /// reduced in place first when `reduce_first`) to `exp` (`bit_length >= 3`) modulo `odd_mod`,
    /// writing the `odd_mod.len()`-limb result into `acc_mn[..odd_mod.len()]`.
    pub(crate) const fn power_odd_mag(
      acc_mn: &mut [Limb],
      reduce_first: bool,
      exp: MagSlice<'_>,
      odd_mod: &[Limb],
      table_cap_limbs: usize,
      work: &mut [Limb],
      t: Thresholds,
    ) {
      let n = odd_mod.len();
      let exp_bits = exp.bit_length();
      let max_bn = if reduce_first { acc_mn.len() } else { 0 };
      debug_assert!(
        n >= 1
          && acc_mn.len() >= n
          && exp_bits >= 2
          && work.len() >= power_odd_acc_need(max_bn, exp_bits, n, table_cap_limbs, t),
        "the working space is short"
      );
      let inv_len = if n >= t.whole_inverse { n } else { 0 };
      let (inv_whole, after_inv) = work.split_at_mut(inv_len);
      if n >= t.whole_inverse {
        let (e_buf, inv_sc) = after_inv.split_at_mut(n);
        invert_odd(inv_whole, odd_mod, e_buf, inv_sc, t);
      }
      let w = window_for_limbs(exp_bits, n, table_cap_limbs);
      let entries = 1usize << (w - 1);
      let (table, step_work) = after_inv.split_at_mut(entries * n);
      if reduce_first {
        reduce_acc_in_place(acc_mn, odd_mod, step_work, t);
      }
      let acc = acc_mn.split_at_mut(n).0;
      let rn = slice_significant(acc);
      if rn == 0 {
        return;
      }
      let mut i = 0;
      while i < n {
        step_work[i] = 0;
        i += 1;
      }
      let mut j = 0;
      while j < rn {
        step_work[n + j] = acc[j];
        j += 1;
      }
      rem_wide_in(table.split_at_mut(n).0, step_work, n + rn, odd_mod, t);
      let ctx = Montgomery {
        modulus: odd_mod,
        inverse: inv_whole,
        limb_inverse: inverse_of_odd_limb(odd_mod[0]).wrapping_neg(),
        thresholds: t,
      };
      if w > 1 {
        copy_limbs(acc, table.split_at(n).0);
        montgomery_square(acc, ctx, step_work);
        let mut idx = 1;
        while idx < entries {
          let (done, rest_table) = table.split_at_mut(idx * n);
          let (entry, _) = rest_table.split_at_mut(n);
          copy_limbs(entry, done.split_at((idx - 1) * n).1);
          montgomery_mul(entry, acc, ctx, step_work);
          idx += 1;
        }
      }
      let (_, first, mut top) = window_step_mag(exp, exp_bits, w);
      let first_idx = match first {
        Some(idx) => idx,
        None => unreachable!(),
      };
      copy_limbs(acc, part(table, first_idx * n, n));
      while top > 0 {
        let (squarings, entry, next) = window_step_mag(exp, top, w);
        let mut s = 0;
        while s < squarings {
          montgomery_square(acc, ctx, step_work);
          s += 1;
        }
        if let Some(entry_idx) = entry {
          montgomery_mul(acc, part(table, entry_idx * n, n), ctx, step_work);
        }
        top = next;
      }
      let (t_buf, rest) = step_work.split_at_mut(2 * n);
      let (low, high) = t_buf.split_at_mut(n);
      copy_limbs(low, acc);
      let mut k = 0;
      while k < n {
        high[k] = 0;
        k += 1;
      }
      montgomery_reduce(acc, t_buf, ctx, rest);
    }

    /// Raises the base initially stored in `out` (`len_two = ceil(t_bits / B)` limbs) to `exp`
    /// (`bit_length >= 3`) modulo `2^t_bits`, in place in `out`.
    pub(crate) const fn power_two_mag(
      out: &mut [Limb],
      exp: MagSlice<'_>,
      t_bits: u32,
      table_cap_limbs: usize,
      work: &mut [Limb],
      t: Thresholds,
    ) {
      let len_two = t_bits.div_ceil(Limb::BITS) as usize;
      let exp_bits = exp.bit_length();
      debug_assert!(
        t_bits >= 1
          && out.len() == len_two
          && exp_bits >= 2
          && work.len() >= power_two_need(exp_bits, len_two, table_cap_limbs, t),
        "the working space is short"
      );
      match slice_lowest_one(out) {
        None => return,
        Some(low_one) if low_one >= t_bits => {
          let mut i = 0;
          while i < len_two {
            out[i] = 0;
            i += 1;
          }
          return;
        }
        Some(low_one) if low_one > 0 => {
          let threshold = t_bits.div_ceil(low_one);
          if exp.ge_u32(threshold) {
            let mut i = 0;
            while i < len_two {
              out[i] = 0;
              i += 1;
            }
            return;
          }
        }
        Some(_) => {}
      }
      let w = window_for_limbs(exp_bits, len_two, table_cap_limbs);
      let entries = 1usize << (w - 1);
      let (table, step_work) = work.split_at_mut(entries * len_two);
      copy_limbs(table.split_at_mut(len_two).0, out);
      let rem_bits = t_bits % Limb::BITS;
      if rem_bits != 0 {
        table[len_two - 1] &= ((1 as Limb) << rem_bits) - 1;
      }
      if w > 1 {
        copy_limbs(out, table.split_at(len_two).0);
        low_square(out, t, step_work);
        let mut idx = 1;
        while idx < entries {
          let (done, rest_table) = table.split_at_mut(idx * len_two);
          let (entry, _) = rest_table.split_at_mut(len_two);
          copy_limbs(entry, done.split_at((idx - 1) * len_two).1);
          low_mul(entry, out, t, step_work);
          idx += 1;
        }
      }
      let (_, first, mut top) = window_step_mag(exp, exp_bits, w);
      let first_idx = match first {
        Some(idx) => idx,
        None => unreachable!(),
      };
      copy_limbs(out, part(table, first_idx * len_two, len_two));
      while top > 0 {
        let (squarings, entry, next) = window_step_mag(exp, top, w);
        let mut s = 0;
        while s < squarings {
          low_square(out, t, step_work);
          s += 1;
        }
        if let Some(entry_idx) = entry {
          low_mul(out, part(table, entry_idx * len_two, len_two), t, step_work);
        }
        top = next;
      }
      if rem_bits != 0 {
        out[len_two - 1] &= ((1 as Limb) << rem_bits) - 1;
      }
    }

    /// Zero-extends or truncates `value` to `M` limbs.
    pub(crate) const fn resize<const N: usize, const M: usize>(value: &[Limb; N]) -> [Limb; M] {
      let mut resized = [0; M];
      let mut i = 0;
      while i < N && i < M {
        resized[i] = value[i];
        i += 1;
      }
      resized
    }

    /// `value` in `M` limbs, or `None` if it does not fit: a limb that truncation drops is not
    /// zero.
    pub(crate) const fn checked_resize<const N: usize, const M: usize>(
      value: &[Limb; N],
    ) -> Option<[Limb; M]> {
      let resized = resize::<N, M>(value);
      // Extending back restores every limb exactly when no dropped limb was nonzero.
      if eq(&resize::<M, N>(&resized), value) {
        Some(resized)
      } else {
        None
      }
    }

    /// The number of bytes of a limb.
    const LIMB_BYTES: usize = (Limb::BITS / 8) as usize;

    /// The byte of `value` at `index`: its bits from `8 * index` to `8 * index + 7`. Requires
    /// `index < B * N / 8`.
    #[inline]
    pub(crate) const fn byte_at<const N: usize>(value: &[Limb; N], index: usize) -> u8 {
      // The offset of the byte in bits, which a `u64` holds for every index of the limbs.
      let bit = 8 * index as u64;
      (value[(bit / Limb::BITS as u64) as usize] >> (bit % Limb::BITS as u64) as u32) as u8
    }

    /// The 64-bit word at `index` of the integer in `value`, its bits from `64 * index` to
    /// `64 * index + 63`, extended beyond the limbs by copies of `fill`: zero for an unsigned
    /// integer, and the bits of its sign for one in two's complement. A word joins `64 / B` limbs,
    /// the least significant first, or is the low or the high half of a limb of 128 bits.
    pub(crate) const fn extended_word<const N: usize>(
      value: &[Limb; N],
      index: usize,
      fill: Limb,
    ) -> u64 {
      if Limb::BITS == 128 {
        let limb = if index / 2 < N { value[index / 2] } else { fill };
        return (limb as u128 >> (64 * (index % 2))) as u64;
      }
      let per_word = (u64::BITS / Limb::BITS) as usize;
      // The index of the first limb of the word, which saturates far beyond the limbs, where every
      // limb is the fill.
      let first = index.saturating_mul(per_word);
      let mut word = 0;
      let mut k = 0;
      while k < per_word {
        let i = first.saturating_add(k);
        let limb = if i < N { value[i] } else { fill };
        word |= (limb as u64) << (Limb::BITS * k as u32);
        k += 1;
      }
      word
    }

    /// The 64-bit word at `index` of `value`, as [`extended_word`] gives it: zero beyond the limbs.
    #[inline]
    pub(crate) const fn word<const N: usize>(value: &[Limb; N], index: usize) -> u64 {
      extended_word(value, index, 0)
    }

    /// The low 128 bits of `value`, extended beyond its limbs by copies of `fill`, and whether
    /// every limb above them is `fill`, so that those bits, extended by `fill`, hold the value.
    pub(crate) const fn low_u128<const N: usize>(value: &[Limb; N], fill: Limb) -> (u128, bool) {
      let high = extended_word(value, 1, fill) as u128;
      let low = high << 64 | extended_word(value, 0, fill) as u128;
      // 128 is a multiple of the bits of every limb type, so a limb is below the low 128 bits or
      // above them.
      let mut i = (128 / Limb::BITS) as usize;
      while i < N {
        if value[i] != fill {
          return (low, false);
        }
        i += 1;
      }
      (low, true)
    }

    /// Compares `value` with `rhs`, as integers: a value with a bit set from index 128 up is the
    /// greater, and another compares its low 128 bits.
    pub(crate) const fn compare_u128<const N: usize>(value: &[Limb; N], rhs: u128) -> Ordering {
      match low_u128(value, 0) {
        (low, true) => order::cmp_u128(low, rhs),
        (_, false) => Ordering::Greater,
      }
    }

    /// Compares `value` with `rhs`, as integers: `value` is above every negative `rhs`.
    #[inline]
    pub(crate) const fn compare_i128<const N: usize>(value: &[Limb; N], rhs: i128) -> Ordering {
      if rhs < 0 {
        Ordering::Greater
      } else {
        compare_u128(value, rhs as u128)
      }
    }

    /// `value` in limbs. Requires `value < 2^(B * N)`.
    pub(crate) const fn from_u64<const N: usize>(value: u64) -> [Limb; N] {
      let mut limbs = [0; N];
      let mut rest = value;
      let mut i = 0;
      while rest != 0 {
        limbs[i] = rest as Limb;
        // A limb of 64 bits or more takes all of `value`, which a shift by the width of the limb
        // would overflow.
        rest = match rest.checked_shr(Limb::BITS) {
          Some(rest) => rest,
          None => 0,
        };
        i += 1;
      }
      limbs
    }

    /// The bits of the float of `format` nearest to `magnitude`, negated if `negative`, ties to
    /// even, or of the infinity of that sign if the magnitude rounds to `2^(2^(e - 1))` or more,
    /// for `e` bits of exponent. A magnitude of at most `p` bits, the precision of the format,
    /// converts exactly. A longer one keeps its top `p` bits, which round up when the bit below
    /// them, the guard bit, is set and either a lower bit is set or the top bits are odd; a carry
    /// out of them makes one bit more. Zero is `+0.0`, whatever `negative`.
    pub(crate) const fn magnitude_float_bits<const N: usize>(
      magnitude: &[Limb; N],
      negative: bool,
      format: FloatFormat,
    ) -> u64 {
      // The index of the highest one of the magnitude, the exponent of the float.
      let mut log = match checked_ilog2(magnitude) {
        Some(log) => log,
        None => return 0,
      };
      let precision = format.precision();
      // The significand, with its top bit at `precision - 1`, the implicit bit of the format.
      let significand = if log < precision {
        // At most `precision` bits, which the low word holds.
        word(magnitude, 0) << (precision - 1 - log)
      } else {
        let dropped = log + 1 - precision;
        let top = word(&shift_right(magnitude, dropped), 0);
        let guard = dropped - 1;
        let guard_set = (word(magnitude, (guard / 64) as usize) >> (guard % 64)) & 1 == 1;
        let sticky = match lowest_one(magnitude) {
          Some(lowest) => lowest < guard,
          None => false,
        };
        if !(guard_set && (sticky || top & 1 == 1)) {
          top
        } else if top + 1 == 1 << precision {
          log += 1;
          1 << (precision - 1)
        } else {
          top + 1
        }
      };
      let exponent_bits = format.exponent_bits();
      let fraction_bits = precision - 1;
      let sign = (negative as u64) << (fraction_bits + exponent_bits);
      // The biased exponent of every bit set marks the infinities.
      let infinite = (1 << exponent_bits) - 1;
      let biased = log as u64 + (1 << (exponent_bits - 1)) - 1;
      if biased >= infinite {
        sign | infinite << fraction_bits
      } else {
        sign | biased << fraction_bits | (significand & ((1 << fraction_bits) - 1))
      }
    }

    /// The bits of the float of `format` nearest to `value`, ties to even, or of the infinity
    /// above its range, as [`magnitude_float_bits`] gives them for a value that is not negative.
    #[inline]
    pub(crate) const fn float_bits<const N: usize>(value: &[Limb; N], format: FloatFormat) -> u64 {
      magnitude_float_bits(value, false, format)
    }

    /// `rounded`, a float rounded to an integer, as a value of `bits` bits, or the error of a value
    /// outside their range: `NegOverflow` for a negative value but zero, and `PosOverflow` for a
    /// magnitude of more than `bits` bits. Requires `bits <= B * N`.
    pub(crate) const fn place_magnitude<const N: usize>(
      rounded: Rounded,
      bits: u32,
    ) -> Result<[Limb; N], FromFloatError> {
      match float::check_range(rounded, bits, false) {
        // The magnitude is below `2^bits`, so its significand is below `2^(B * N)`.
        Ok(()) => Ok(shift_left(&from_u64(rounded.significand), rounded.shift)),
        Err(error) => Err(error),
      }
    }

    /// Writes the low `out.len()` bytes of `value` to `out`, least significant first, or most
    /// significant first if `big_endian`. The upper layer writes with it too: the limbs hold the
    /// bits of a value of either sign, and for one in two's complement the copies of its sign above
    /// them. Requires `out.len() <= B * N / 8`.
    pub(crate) const fn write_bytes<const N: usize>(
      value: &[Limb; N],
      out: &mut [u8],
      big_endian: bool,
    ) {
      let len = out.len();
      let mut k = 0;
      while k < len {
        out[slice::index(len, k, big_endian)] = byte_at(value, k);
        k += 1;
      }
    }

    /// The low `B * N` bits of the integer in `bytes`, least significant byte first, or most
    /// significant first if `big_endian`, extended beyond its bytes by copies of `fill`: zero for
    /// an unsigned integer, and the bits of its sign for one in two's complement.
    pub(crate) const fn read_bytes<const N: usize>(
      bytes: &[u8],
      big_endian: bool,
      fill: u8,
    ) -> [Limb; N] {
      let mut value = [0; N];
      let mut i = 0;
      while i < N {
        let mut j = 0;
        while j < LIMB_BYTES {
          let byte = slice::byte(bytes, LIMB_BYTES * i + j, big_endian, fill) as Limb;
          value[i] |= byte << (8 * j) as u32;
          j += 1;
        }
        i += 1;
      }
      value
    }

    /// The integer in `bytes`, least significant byte first, or most significant first if
    /// `big_endian`, unsigned, as a value of `bits` bits, or `None` if it is `2^bits` or more,
    /// whatever the number of bytes. No bytes are zero. Requires `bits <= B * N`.
    pub(crate) const fn checked_read_bytes<const N: usize>(
      bytes: &[u8],
      big_endian: bool,
      bits: u32,
    ) -> Option<[Limb; N]> {
      if slice::fits_bits(bytes, big_endian, bits, false) {
        Some(read_bytes(bytes, big_endian, 0))
      } else {
        None
      }
    }

    /// The integer in `bytes`, read as [`checked_read_bytes`] reads it, modulo `2^bits`. Requires
    /// `bits <= B * N`.
    #[inline]
    pub(crate) const fn wrapping_read_bytes<const N: usize>(
      bytes: &[u8],
      big_endian: bool,
      bits: u32,
    ) -> [Limb; N] {
      zero_extend(&read_bytes(bytes, big_endian, 0), bits)
    }

    /// The integer in `bytes`, read as [`checked_read_bytes`] reads it, or `2^bits - 1`, the
    /// largest value of `bits` bits, if it is above that. Requires `bits <= B * N`.
    #[inline]
    pub(crate) const fn saturating_read_bytes<const N: usize>(
      bytes: &[u8],
      big_endian: bool,
      bits: u32,
    ) -> [Limb; N] {
      match checked_read_bytes(bytes, big_endian, bits) {
        Some(value) => value,
        None => max_of_bits(bits),
      }
    }

    /// Bits `start..start + bits` of `source`, zero-extended to `N` limbs: bit `start + k` of
    /// `source` becomes bit `k`, and every bit from `bits` up is zero. Requires `bits <= B * N`
    /// and `start + bits <= 128`.
    #[inline]
    pub(crate) const fn extract_bits<const N: usize>(
      source: u128,
      start: u32,
      bits: u32,
    ) -> [Limb; N] {
      wrapping_read_bytes(&source.unbounded_shr(start).to_le_bytes(), false, bits)
    }

    /// The low `bits / 8` bytes of `value` in reverse order: the limbs that hold the width,
    /// reversed limb by limb and byte by byte, hold them above the bytes of the top limb that are
    /// above the width, which a shift removes. Requires `bits` to be a multiple of 8,
    /// `bits <= B * N` and `value < 2^bits`.
    pub(crate) const fn swap_bytes_bits<const N: usize>(value: &[Limb; N], bits: u32) -> [Limb; N] {
      let limbs = bits.div_ceil(Limb::BITS) as usize;
      let mut swapped = [0; N];
      let mut i = 0;
      while i < limbs {
        swapped[i] = value[limbs - 1 - i].swap_bytes();
        i += 1;
      }
      let gap = (Limb::BITS - bits % Limb::BITS) % Limb::BITS;
      shr(&swapped, gap)
    }

    /// The limb that extends the integer in `limbs`, least significant limb first, read in two's
    /// complement if `signed`: `Limb::MAX`, the copies of its sign, if the top bit of its last limb
    /// is set, and zero otherwise, as for an unsigned integer and for no limbs.
    #[inline]
    pub(crate) const fn limbs_fill(limbs: &[Limb], signed: bool) -> Limb {
      match limbs.last() {
        Some(&top) if signed && top >> (Limb::BITS - 1) != 0 => Limb::MAX,
        _ => 0,
      }
    }

    /// Returns `true` if the integer in `limbs`, least significant limb first, read in two's
    /// complement if `signed` and unsigned otherwise, is within the range of `bits` bits: every bit
    /// from index `bits` up is zero for an unsigned integer, and every bit from index `bits - 1` up
    /// copies the sign for a signed one, whose zero bits hold only zero, as for an unsigned one.
    pub(crate) const fn limbs_fit_bits(limbs: &[Limb], bits: u32, signed: bool) -> bool {
      // The lowest bit that must equal the bits of `fill`, and `fill`.
      let (low, fill) = if signed && bits > 0 {
        (bits - 1, limbs_fill(limbs, true))
      } else {
        (bits, 0)
      };
      // The index of the limb that holds bit `low`, compared before it is narrowed to `usize`,
      // which can have fewer bits than `u32`, and the bits below `low` in that limb.
      let (first, below) = ((low / Limb::BITS) as u64, low % Limb::BITS);
      let len = limbs.len();
      let mut k = if first < len as u64 {
        first as usize
      } else {
        len
      };
      while k < len {
        let differ = limbs[k] ^ fill;
        let excess = if k as u64 == first {
          differ >> below
        } else {
          differ
        };
        if excess != 0 {
          return false;
        }
        k += 1;
      }
      true
    }

    /// The low `B * N` bits of the integer in `limbs`, least significant limb first, extended
    /// beyond its limbs by copies of `fill`: zero for an unsigned integer, and the bits of its sign
    /// for one in two's complement.
    pub(crate) const fn read_limbs<const N: usize>(limbs: &[Limb], fill: Limb) -> [Limb; N] {
      let mut value = [fill; N];
      let mut i = 0;
      while i < N && i < limbs.len() {
        value[i] = limbs[i];
        i += 1;
      }
      value
    }

    /// The integer in `limbs`, least significant limb first, unsigned, as a value of `bits` bits,
    /// or `None` if it is `2^bits` or more, whatever the number of limbs. No limbs are zero.
    /// Requires `bits <= B * N`.
    pub(crate) const fn checked_read_limbs<const N: usize>(
      limbs: &[Limb],
      bits: u32,
    ) -> Option<[Limb; N]> {
      if limbs_fit_bits(limbs, bits, false) {
        Some(read_limbs(limbs, 0))
      } else {
        None
      }
    }

    /// The integer in `limbs`, read as [`checked_read_limbs`] reads it, modulo `2^bits`. Requires
    /// `bits <= B * N`.
    #[inline]
    pub(crate) const fn wrapping_read_limbs<const N: usize>(
      limbs: &[Limb],
      bits: u32,
    ) -> [Limb; N] {
      zero_extend(&read_limbs(limbs, 0), bits)
    }

    /// The integer in `limbs`, read as [`checked_read_limbs`] reads it, or `2^bits - 1`, the
    /// largest value of `bits` bits, if it is above that. Requires `bits <= B * N`.
    #[inline]
    pub(crate) const fn saturating_read_limbs<const N: usize>(
      limbs: &[Limb],
      bits: u32,
    ) -> [Limb; N] {
      match checked_read_limbs(limbs, bits) {
        Some(value) => value,
        None => max_of_bits(bits),
      }
    }
  };
  (signed limb: $limb:ident, signed: $signed:ident, unsigned: $unsigned:ident) => {
    use ::core::{cmp::Ordering, num::ParseIntError};

    use $crate::int::unsigned::$unsigned;
    use $crate::{
      FromFloatError,
      int::{
        float::{self, FloatFormat, Rounded},
        order, parse_errors, slice,
      },
      layout::Work,
      rounding::RoundingMode,
    };

    /// The type of a limb: an unsigned integer of `B` bits.
    type Limb = $limb;

    /// The signed integer of `B` bits, which reads the top limb with its sign.
    type SignedLimb = $signed;

    #[inline]
    pub(crate) const fn is_negative<const N: usize>(value: &[Limb; N]) -> bool {
      // No limbs hold only zero, and have no top limb.
      N > 0 && (value[N - 1] as SignedLimb) < 0
    }

    #[inline]
    pub(crate) const fn is_zero<const N: usize>(value: &[Limb; N]) -> bool {
      $unsigned::is_zero(value)
    }

    #[inline]
    pub(crate) const fn is_positive<const N: usize>(value: &[Limb; N]) -> bool {
      !is_negative(value) && !is_zero(value)
    }

    /// Returns `true` if `value` is one, which no limbs hold.
    #[inline]
    pub(crate) const fn is_one<const N: usize>(value: &[Limb; N]) -> bool {
      $unsigned::is_one(value)
    }

    /// `-1`, `0` or `1` as the sign of `value`.
    pub(crate) const fn signum<const N: usize>(value: &[Limb; N]) -> [Limb; N] {
      if is_negative(value) {
        [Limb::MAX; N]
      } else if $unsigned::is_zero(value) {
        [0; N]
      } else {
        // A positive value has a limb, which `one` sets.
        $unsigned::one()
      }
    }

    /// Compares `lhs` and `rhs`: the top limbs as `SignedLimb`, then the others as `Limb`, most
    /// significant first.
    pub(crate) const fn cmp<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> Ordering {
      // No limbs hold only zero, and have no top limb.
      if N == 0 {
        return Ordering::Equal;
      }
      let lhs_top = lhs[N - 1] as SignedLimb;
      let rhs_top = rhs[N - 1] as SignedLimb;
      if lhs_top < rhs_top {
        Ordering::Less
      } else if lhs_top > rhs_top {
        Ordering::Greater
      } else {
        $unsigned::cmp_below(lhs, rhs, N - 1)
      }
    }

    #[inline]
    pub(crate) const fn le<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> bool {
      !matches!(cmp(lhs, rhs), Ordering::Greater)
    }

    /// `lhs + rhs`, or `None` if the sum is not representable.
    pub(crate) const fn checked_add<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
    ) -> Option<[Limb; N]> {
      let (sum, _) = $unsigned::overflowing_add(lhs, rhs);
      // The sum overflows exactly when the operands have the same sign and the wrapped sum
      // the other.
      if is_negative(lhs) == is_negative(rhs) && is_negative(&sum) != is_negative(lhs) {
        None
      } else {
        Some(sum)
      }
    }

    /// `lhs - rhs`, or `None` if the difference is not representable.
    pub(crate) const fn checked_sub<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
    ) -> Option<[Limb; N]> {
      let (difference, _) = $unsigned::overflowing_sub(lhs, rhs);
      // The difference overflows exactly when the operands have different signs and the wrapped
      // difference has the sign of `rhs`.
      if is_negative(lhs) != is_negative(rhs) && is_negative(&difference) != is_negative(lhs) {
        None
      } else {
        Some(difference)
      }
    }

    /// `-value` modulo `2^(B * N)`: `!value + 1`, which maps `MIN` to itself.
    pub(crate) const fn wrapping_neg<const N: usize>(value: &[Limb; N]) -> [Limb; N] {
      let mut negated = [0; N];
      let mut carry = true;
      let mut i = 0;
      while i < N {
        let (limb, overflow) = (!value[i]).overflowing_add(carry as Limb);
        negated[i] = limb;
        carry = overflow;
        i += 1;
      }
      negated
    }

    /// `-value`. Requires `value != MIN`.
    #[inline]
    pub(crate) const fn neg<const N: usize>(value: &[Limb; N]) -> [Limb; N] {
      let negated = wrapping_neg(value);
      debug_assert!(
        $unsigned::is_zero(value) || is_negative(value) != is_negative(&negated),
        "negation overflowed"
      );
      negated
    }

    /// `|value|`. Requires `value != MIN`.
    #[inline]
    pub(crate) const fn abs<const N: usize>(value: &[Limb; N]) -> [Limb; N] {
      if is_negative(value) {
        neg(value)
      } else {
        *value
      }
    }

    /// `|value|` as an unsigned integer, which also holds `|MIN| = 2^(B * N - 1)`.
    #[inline]
    pub(crate) const fn unsigned_abs<const N: usize>(value: &[Limb; N]) -> [Limb; N] {
      if is_negative(value) {
        wrapping_neg(value)
      } else {
        *value
      }
    }

    /// The value with the magnitude `magnitude`, negated if `negative`, or `None` if it is not
    /// representable.
    const fn checked_from_magnitude<const N: usize>(
      magnitude: &[Limb; N],
      negative: bool,
    ) -> Option<[Limb; N]> {
      if !negative {
        return if is_negative(magnitude) {
          None
        } else {
          Some(*magnitude)
        };
      }
      // A magnitude from 1 to `2^(B * N - 1)` negates to a value with the sign bit set.
      let negated = wrapping_neg(magnitude);
      if $unsigned::is_zero(magnitude) || is_negative(&negated) {
        Some(negated)
      } else {
        None
      }
    }

    /// The value with the magnitude `magnitude`, negated if `negative`. Requires it to be
    /// representable.
    #[inline]
    const fn from_magnitude<const N: usize>(magnitude: &[Limb; N], negative: bool) -> [Limb; N] {
      debug_assert!(
        checked_from_magnitude(magnitude, negative).is_some(),
        "signed result overflowed"
      );
      if negative {
        wrapping_neg(magnitude)
      } else {
        *magnitude
      }
    }

    /// `10^exp`. Requires `10^exp` to be representable.
    #[inline]
    pub(crate) const fn pow10<const N: usize>(exp: u32) -> [Limb; N] {
      from_magnitude(&$unsigned::pow10(exp), false)
    }

    /// `10^digits - 1`, the largest magnitude with `digits` decimal digits. Requires `10^digits`
    /// to be representable.
    #[inline]
    pub(crate) const fn max_magnitude<const N: usize>(digits: u32) -> [Limb; N] {
      from_magnitude(&$unsigned::max_magnitude(digits), false)
    }

    /// `lhs * rhs`. Requires the product to be representable.
    #[inline]
    pub(crate) const fn mul<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> [Limb; N] {
      let magnitude = $unsigned::mul(&unsigned_abs(lhs), &unsigned_abs(rhs));
      from_magnitude(&magnitude, is_negative(lhs) != is_negative(rhs))
    }

    /// `value * 10^exp`. Requires the product to be representable.
    #[inline]
    pub(crate) const fn mul_pow10<const N: usize>(value: &[Limb; N], exp: u32) -> [Limb; N] {
      from_magnitude(
        &$unsigned::mul_pow10(&unsigned_abs(value), exp),
        is_negative(value),
      )
    }

    /// `value * 10^exp`, or `None` if the product is not representable.
    pub(crate) const fn checked_mul_pow10<const N: usize>(
      value: &[Limb; N],
      exp: u32,
    ) -> Option<[Limb; N]> {
      match $unsigned::checked_mul_pow10(&unsigned_abs(value), exp) {
        Some(magnitude) => checked_from_magnitude(&magnitude, is_negative(value)),
        None => None,
      }
    }

    /// Quotient and remainder of `value / 10^exp`, rounding toward zero. As with `/` and `%`, both
    /// have the sign of `value`.
    pub(crate) const fn div_rem_pow10<const N: usize>(
      value: &[Limb; N],
      exp: u32,
    ) -> ([Limb; N], [Limb; N]) {
      let (quotient, remainder) = $unsigned::div_rem_pow10(&unsigned_abs(value), exp);
      // Both magnitudes are at most `|value|`, so each is exact with the sign of `value`.
      let negative = is_negative(value);
      (
        from_magnitude(&quotient, negative),
        from_magnitude(&remainder, negative),
      )
    }

    /// Quotient and remainder of `lhs / rhs`, rounding toward zero. As with `/` and `%`, the
    /// remainder has the sign of `lhs`. Requires `rhs != 0`, and `rhs != -1` if `lhs == MIN`.
    pub(crate) const fn div_rem<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
    ) -> ([Limb; N], [Limb; N]) {
      // The magnitudes are unsigned, which also holds `|MIN|`. The quotient's magnitude is at
      // most `|lhs|`, and the remainder's below `|rhs|`.
      let (quotient, remainder) = $unsigned::div_rem(&unsigned_abs(lhs), &unsigned_abs(rhs));
      (
        from_magnitude(&quotient, is_negative(lhs) != is_negative(rhs)),
        from_magnitude(&remainder, is_negative(lhs)),
      )
    }

    /// Quotient and remainder of `lhs / rhs` rounded toward zero, placing working space according
    /// to `place`. Requires `rhs != 0`, and `rhs != -1` if `lhs == MIN`.
    pub(crate) fn div_rem_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      place: Work,
    ) -> ([Limb; N], [Limb; N]) {
      let (quotient, remainder) =
        $unsigned::div_rem_at(&unsigned_abs(lhs), &unsigned_abs(rhs), place);
      (
        from_magnitude(&quotient, is_negative(lhs) != is_negative(rhs)),
        from_magnitude(&remainder, is_negative(lhs)),
      )
    }

    /// `value / divisor` rounded to an integer with `mode`, the remainder of the division rounded
    /// toward zero, which has the sign of `value`, and whether `mode` rounded the quotient away
    /// from zero. Requires `divisor > 0`.
    pub(crate) const fn round_div<const N: usize>(
      value: &[Limb; N],
      divisor: &[Limb; N],
      mode: RoundingMode,
    ) -> ([Limb; N], [Limb; N], bool) {
      let (quotient, remainder) = div_rem(value, divisor);
      // The sign of the value, which the quotient loses when it is zero. A positive divisor is its
      // own magnitude.
      let negative = is_negative(value);
      let away = $unsigned::rounds_away(
        &unsigned_abs(&quotient),
        &unsigned_abs(&remainder),
        divisor,
        negative,
        mode,
      );
      // Rounding away needs a nonzero remainder, so the divisor is at least 2 and `|quotient|` at
      // most half of `|value|`: one step further from zero is representable, so the wrapping
      // arithmetic is exact.
      let rounded = if !away {
        quotient
      } else if negative {
        $unsigned::overflowing_sub(&quotient, &$unsigned::one()).0
      } else {
        $unsigned::overflowing_add(&quotient, &$unsigned::one()).0
      };
      (rounded, remainder, away)
    }

    /// Writes the decimal digits of `|value|` to the end of `buf`, without leading zeros (zero is a
    /// single `0`), and returns the index of the first digit. Requires `buf` to hold every digit
    /// of `|value|`, which `DIGITS_PER_LIMB * N` bytes of the lower layer do.
    #[inline]
    pub(crate) const fn write_digits_into<const N: usize>(
      value: &[Limb; N],
      buf: &mut [u8],
    ) -> usize {
      $unsigned::write_digits_into(&unsigned_abs(value), buf)
    }

    /// Appends the ASCII digits in `bytes[start..end]` to `value`, computing `value * 10 + d` for
    /// each digit `d` and skipping every other byte, such as the separators `_` and `.`. Requires
    /// `value` not to be negative and a representable result.
    #[inline]
    pub(crate) const fn push_digits<const N: usize>(
      value: &[Limb; N],
      bytes: &[u8],
      start: usize,
      end: usize,
    ) -> [Limb; N] {
      from_magnitude(&$unsigned::push_digits(value, bytes, start, end), false)
    }

    /// Parses `src`, an optional `+` or `-` and the digits of `radix`, as a value of `bits` bits in
    /// two's complement, with the errors of the native `from_str_radix`: `Empty` for no bytes,
    /// `InvalidDigit` for a lone sign, and those of `parse_magnitude` for the magnitude, which is
    /// at most `2^(bits - 1) - 1`, or `2^(bits - 1)` after `-`, and zero at zero bits. Requires
    /// `2 <= radix <= 36` and `bits <= B * N`.
    pub(crate) const fn from_str_radix_bits<const N: usize>(
      src: &[u8],
      radix: u32,
      bits: u32,
    ) -> Result<[Limb; N], ParseIntError> {
      let (negative, digits) = match src {
        [] => return Err(parse_errors::EMPTY),
        [b'+' | b'-'] => return Err(parse_errors::INVALID_DIGIT),
        [b'+', digits @ ..] => (false, digits),
        [b'-', digits @ ..] => (true, digits),
        digits => (false, digits),
      };
      // Zero bits hold only zero, the one magnitude below `2^0`.
      let (limit, power) = if bits == 0 {
        (0, false)
      } else {
        (bits - 1, negative)
      };
      match $unsigned::parse_magnitude::<N, false>(digits, radix, limit, power, negative) {
        // A magnitude of at most `2^(bits - 1)` negates in `N` limbs to a value whose bits above
        // the width copy its sign.
        Ok(magnitude) if negative => Ok(wrapping_neg(&magnitude)),
        result => result,
      }
    }

    /// Sign-extends or truncates `value` to `M` limbs.
    pub(crate) const fn resize<const N: usize, const M: usize>(value: &[Limb; N]) -> [Limb; M] {
      let fill = if is_negative(value) { Limb::MAX } else { 0 };
      let mut resized = [fill; M];
      let mut i = 0;
      while i < N && i < M {
        resized[i] = value[i];
        i += 1;
      }
      resized
    }

    /// `value` in `M` limbs, or `None` if it is not representable in `M` limbs.
    pub(crate) const fn checked_resize<const N: usize, const M: usize>(
      value: &[Limb; N],
    ) -> Option<[Limb; M]> {
      let resized = resize::<N, M>(value);
      // Sign-extending back restores every limb exactly when truncation dropped only copies of the
      // sign bit that remains.
      if $unsigned::eq(&resize::<M, N>(&resized), value) {
        Some(resized)
      } else {
        None
      }
    }

    /// `value` with every bit at index `bits - 1` or above set to bit `bits - 1`: the two's
    /// complement integer of `bits` bits in the low bits of `value`, sign-extended to `N` limbs, or
    /// zero for zero bits. Requires `bits <= B * N`.
    pub(crate) const fn sign_extend<const N: usize>(value: &[Limb; N], bits: u32) -> [Limb; N] {
      // Zero bits hold only zero, and have no sign bit to copy.
      if bits == 0 {
        return [0; N];
      }
      let top = ((bits - 1) / Limb::BITS) as usize;
      // Shifting bit `bits - 1` to the top of its limb and back with an arithmetic shift copies it
      // into the bits above.
      let shift = Limb::BITS - 1 - (bits - 1) % Limb::BITS;
      let mut extended = *value;
      extended[top] = (((value[top] << shift) as SignedLimb) >> shift) as Limb;
      let fill = if (extended[top] as SignedLimb) < 0 {
        Limb::MAX
      } else {
        0
      };
      let mut i = top + 1;
      while i < N {
        extended[i] = fill;
        i += 1;
      }
      extended
    }

    /// Returns `true` if `value` is within the range of `bits` bits, from `-2^(bits - 1)` to
    /// `2^(bits - 1) - 1`, or is zero for zero bits. Requires `bits <= B * N`.
    #[inline]
    pub(crate) const fn fits_bits<const N: usize>(value: &[Limb; N], bits: u32) -> bool {
      // Sign-extending from bit `bits - 1` changes only a value outside the range.
      $unsigned::eq(&sign_extend(value, bits), value)
    }

    /// `2^(bits - 1) - 1`, the largest value of `bits` bits, or zero for zero bits. Requires
    /// `bits <= B * N`.
    #[inline]
    pub(crate) const fn max_of_bits<const N: usize>(bits: u32) -> [Limb; N] {
      if bits == 0 {
        [0; N]
      } else {
        $unsigned::max_of_bits(bits - 1)
      }
    }

    /// `-2^(bits - 1)`, the smallest value of `bits` bits, or zero for zero bits. Requires
    /// `bits <= B * N`.
    pub(crate) const fn min_of_bits<const N: usize>(bits: u32) -> [Limb; N] {
      // Complementing the largest value, which is zero at zero bits, would give -1.
      if bits == 0 {
        return [0; N];
      }
      // Every bit from index `bits - 1` up is set, and every bit below it is clear.
      let mut min = max_of_bits::<N>(bits);
      let mut i = 0;
      while i < N {
        min[i] = !min[i];
        i += 1;
      }
      min
    }

    /// `lhs + rhs` wrapped to `bits` bits, and whether the sum is outside the range of `bits`
    /// bits. Requires `bits <= B * N` and both values within that range.
    pub(crate) const fn overflowing_add_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], bool) {
      let (raw, _) = $unsigned::overflowing_add(lhs, rhs);
      // The sum overflows `B * N` bits when the operands have the same sign and the wrapped sum
      // the other.
      let overflow = is_negative(lhs) == is_negative(rhs) && is_negative(&raw) != is_negative(lhs);
      let wrapped = sign_extend(&raw, bits);
      (wrapped, overflow || !$unsigned::eq(&wrapped, &raw))
    }

    /// `lhs - rhs` wrapped to `bits` bits, and whether the difference is outside the range of
    /// `bits` bits. Requires `bits <= B * N` and both values within that range.
    pub(crate) const fn overflowing_sub_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], bool) {
      let (raw, _) = $unsigned::overflowing_sub(lhs, rhs);
      // The difference overflows `B * N` bits when the operands have different signs and the
      // wrapped difference has the sign of `rhs`.
      let overflow = is_negative(lhs) != is_negative(rhs) && is_negative(&raw) != is_negative(lhs);
      let wrapped = sign_extend(&raw, bits);
      (wrapped, overflow || !$unsigned::eq(&wrapped, &raw))
    }

    /// Sign-extends the `magnitude` (negated if `negative`) to `B * N` limbs, wraps it to `bits`
    /// bits, and returns whether the value is outside the range of `bits` bits (or `carried` is
    /// set).
    #[inline]
    const fn finish_bits<const N: usize>(
      magnitude: [Limb; N],
      carried: bool,
      negative: bool,
      bits: u32,
    ) -> ([Limb; N], bool) {
      // The wrapped result is the magnitude modulo `2^(B * N)` with the sign, and it overflows
      // `B * N` bits when the magnitude does not fit them with that sign.
      let raw = if negative {
        wrapping_neg(&magnitude)
      } else {
        magnitude
      };
      let overflow = carried || checked_from_magnitude(&magnitude, negative).is_none();
      let wrapped = sign_extend(&raw, bits);
      (wrapped, overflow || !$unsigned::eq(&wrapped, &raw))
    }

    /// `lhs * rhs` wrapped to `bits` bits, and whether the product is outside the range of `bits`
    /// bits. Requires `bits <= B * N` and both values within that range.
    pub(crate) const fn overflowing_mul_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], bool) {
      let negative = is_negative(lhs) != is_negative(rhs);
      let (magnitude, carried) = $unsigned::overflowing_mul(&unsigned_abs(lhs), &unsigned_abs(rhs));
      finish_bits(magnitude, carried, negative, bits)
    }

    /// `lhs * rhs` wrapped to `bits` bits, and whether the product is outside the range of `bits`
    /// bits, placing working space according to `place`. Requires `bits <= B * N` and both values
    /// within that range.
    pub(crate) fn overflowing_mul_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> ([Limb; N], bool) {
      let negative = is_negative(lhs) != is_negative(rhs);
      let (magnitude, carried) =
        $unsigned::overflowing_mul_at(&unsigned_abs(lhs), &unsigned_abs(rhs), place);
      finish_bits(magnitude, carried, negative, bits)
    }

    /// `-value` wrapped to `bits` bits, and whether `value` is the smallest value of `bits` bits,
    /// whose negation is outside the range. Requires `bits <= B * N` and `value` within that
    /// range.
    pub(crate) const fn overflowing_neg_bits<const N: usize>(
      value: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], bool) {
      let raw = wrapping_neg(value);
      // Only `MIN` of `B * N` bits, whose sign the negation keeps, negates out of range. Zero
      // keeps its sign as well, and does not overflow.
      let overflow = !$unsigned::is_zero(value) && is_negative(&raw) == is_negative(value);
      let wrapped = sign_extend(&raw, bits);
      (wrapped, overflow || !$unsigned::eq(&wrapped, &raw))
    }

    /// `lhs + rhs + carry` wrapped to `bits` bits, and whether the exact sum is outside the range
    /// of `bits` bits. Requires `bits <= B * N` and both values within that range.
    pub(crate) const fn carrying_add_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      carry: bool,
      bits: u32,
    ) -> ([Limb; N], bool) {
      let (sum, overflow) = overflowing_add_bits(lhs, rhs, bits);
      if !carry {
        return (sum, overflow);
      }
      // Zero bits hold neither one nor minus one, so a carry is outside their range, as in the
      // lower layer.
      if bits == 0 {
        return (sum, true);
      }
      // One more is minus one less, and minus one is within the range from one bit.
      let (sum, stepped) = overflowing_sub_bits(&sum, &[Limb::MAX; N], bits);
      // The exact sum is outside the range exactly when one of the two steps is: both are only for
      // a sum of `MIN - 1`, which wraps to `MAX`, and one more is `MIN`.
      (sum, overflow != stepped)
    }

    /// `lhs - rhs - borrow` wrapped to `bits` bits, and whether the exact difference is outside
    /// the range of `bits` bits. Requires `bits <= B * N` and both values within that range.
    pub(crate) const fn borrowing_sub_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      borrow: bool,
      bits: u32,
    ) -> ([Limb; N], bool) {
      let (difference, overflow) = overflowing_sub_bits(lhs, rhs, bits);
      if !borrow {
        return (difference, overflow);
      }
      // Zero bits hold neither one nor minus one, so a borrow is outside their range, as in the
      // lower layer.
      if bits == 0 {
        return (difference, true);
      }
      // One less is minus one more, and minus one is within the range from one bit.
      let (difference, stepped) = overflowing_add_bits(&difference, &[Limb::MAX; N], bits);
      // The exact difference is outside the range exactly when one of the two steps is: both are
      // only for a difference of `MAX + 1`, which wraps to `MIN`, and one less is `MAX`.
      (difference, overflow != stepped)
    }

    /// `lhs + rhs` wrapped to `bits` bits, with `rhs` unsigned, and whether the exact sum is
    /// outside the range of `bits` bits. Requires `bits <= B * N`, `lhs` within that range, and
    /// `rhs < 2^bits`.
    pub(crate) const fn add_unsigned_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], bool) {
      let (sum, overflow) =
        overflowing_add_bits(lhs, &$unsigned::cast_signed_bits(rhs, bits), bits);
      let top = $unsigned::bit(rhs, bits.wrapping_sub(1), bits);
      (sum, overflow != top)
    }

    /// `lhs - rhs` wrapped to `bits` bits, with `rhs` unsigned, and whether the exact difference
    /// is outside the range of `bits` bits. Requires `bits <= B * N`, `lhs` within that range, and
    /// `rhs < 2^bits`.
    pub(crate) const fn sub_unsigned_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], bool) {
      let (difference, overflow) =
        overflowing_sub_bits(lhs, &$unsigned::cast_signed_bits(rhs, bits), bits);
      let top = $unsigned::bit(rhs, bits.wrapping_sub(1), bits);
      (difference, overflow != top)
    }

    /// `-(high * 2^(B * N) + low)` modulo `2^(2 * B * N)`, the two's complement of the pair, the
    /// low `N` limbs first: each limb complemented, and one added through both halves.
    const fn negate_pair<const N: usize>(
      low: &[Limb; N],
      high: &[Limb; N],
    ) -> ([Limb; N], [Limb; N]) {
      let (mut negated_low, mut negated_high) = ([0; N], [0; N]);
      let mut carry = true;
      let mut i = 0;
      while i < N {
        (negated_low[i], carry) = (!low[i]).overflowing_add(carry as Limb);
        i += 1;
      }
      i = 0;
      while i < N {
        (negated_high[i], carry) = (!high[i]).overflowing_add(carry as Limb);
        i += 1;
      }
      (negated_low, negated_high)
    }

    /// `lhs * rhs` in the two's complement of `2 * N` limbs, in two arrays, the low `N` limbs
    /// first. It is within the range of `2 * B * N` bits, so it does not overflow. The lower layer
    /// multiplies the magnitudes, which hold `|MIN|` too, over their significant limbs, so that a
    /// short negative value costs what a short positive one does; the pair is negated when exactly
    /// one operand is negative.
    pub(crate) const fn widening_mul<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
    ) -> ([Limb; N], [Limb; N]) {
      let (low, high) = $unsigned::widening_mul(&unsigned_abs(lhs), &unsigned_abs(rhs));
      if is_negative(lhs) != is_negative(rhs) {
        negate_pair(&low, &high)
      } else {
        (low, high)
      }
    }

    /// `lhs * rhs` in the two's complement of `2 * N` limbs, placing working space according to
    /// `place`.
    pub(crate) fn widening_mul_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      place: Work,
    ) -> ([Limb; N], [Limb; N]) {
      let (low, high) = $unsigned::widening_mul_at(&unsigned_abs(lhs), &unsigned_abs(rhs), place);
      if is_negative(lhs) != is_negative(rhs) {
        negate_pair(&low, &high)
      } else {
        (low, high)
      }
    }

    /// The `2 * N` limbs `low` and `high` of a value in two's complement, the low ones first, with
    /// `addend` sign-extended to them and added. Requires the sum to be within the range of
    /// `2 * B * N` bits.
    const fn add_to_pair<const N: usize>(
      low: &[Limb; N],
      high: &[Limb; N],
      addend: &[Limb; N],
    ) -> ([Limb; N], [Limb; N]) {
      let (low, carry) = $unsigned::overflowing_add(low, addend);
      // The high limbs of a negative addend are all ones, minus one, which a carry out of the low
      // limbs cancels. One more alone is the array of all ones less, and one less alone is that
      // array more.
      let high = match (carry, is_negative(addend)) {
        (true, false) => $unsigned::overflowing_sub(high, &[Limb::MAX; N]).0,
        (false, true) => $unsigned::overflowing_add(high, &[Limb::MAX; N]).0,
        _ => *high,
      };
      (low, high)
    }

    /// `lhs * rhs + carry` as two values of `bits` bits, the low one first: the sum modulo
    /// `2^bits`, unsigned, and the sum divided by `2^bits`, rounded down, within the range of
    /// `bits` bits. Requires `bits <= B * N` and the three values within that range, so that the
    /// sum is within the range of `2 * bits` bits.
    pub(crate) const fn carrying_mul_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      carry: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], [Limb; N]) {
      let (low, high) = widening_mul(lhs, rhs);
      let (low, high) = add_to_pair(&low, &high, carry);
      // The sum has `2 * bits` bits in two's complement, so the bits that the split takes from
      // index `bits` up are the quotient sign-extended.
      $unsigned::split_bits(&low, &high, bits)
    }

    /// `lhs * rhs + carry + add` as two values of `bits` bits, as [`carrying_mul_bits`] gives
    /// `lhs * rhs + carry`. Requires `bits <= B * N` and the four values within the range of
    /// `bits` bits, so that the sum is within the range of `2 * bits` bits.
    pub(crate) const fn carrying_mul_add_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      carry: &[Limb; N],
      add: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], [Limb; N]) {
      let (low, high) = widening_mul(lhs, rhs);
      let (low, high) = add_to_pair(&low, &high, carry);
      let (low, high) = add_to_pair(&low, &high, add);
      // As in `carrying_mul_bits`, the quotient that the split takes is sign-extended.
      $unsigned::split_bits(&low, &high, bits)
    }

    /// `lhs * rhs + carry` as two values of `bits` bits, placing working space according to
    /// `place`. Requires `bits <= B * N` and the three values within that range.
    pub(crate) fn carrying_mul_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      carry: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> ([Limb; N], [Limb; N]) {
      let (low, high) = widening_mul_at(lhs, rhs, place);
      let (low, high) = add_to_pair(&low, &high, carry);
      $unsigned::split_bits(&low, &high, bits)
    }

    /// `lhs * rhs + carry + add` as two values of `bits` bits, placing working space according to
    /// `place`. Requires `bits <= B * N` and the four values within that range.
    pub(crate) fn carrying_mul_add_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      carry: &[Limb; N],
      add: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> ([Limb; N], [Limb; N]) {
      let (low, high) = widening_mul_at(lhs, rhs, place);
      let (low, high) = add_to_pair(&low, &high, carry);
      let (low, high) = add_to_pair(&low, &high, add);
      $unsigned::split_bits(&low, &high, bits)
    }

    /// Returns `true` if `value` is -1, which has every bit set. No limbs hold only zero.
    const fn is_minus_one<const N: usize>(value: &[Limb; N]) -> bool {
      N > 0 && $unsigned::eq(value, &[Limb::MAX; N])
    }

    /// The quotient and the remainder of `lhs / rhs` rounded toward zero, the remainder with the
    /// sign of `lhs`, and whether the quotient is outside the range of `bits` bits, as it is only
    /// for `MIN / -1`, whose quotient wraps to `MIN` with the remainder zero; or `None` if `rhs` is
    /// zero. Requires `bits <= B * N` and both values within that range.
    pub(crate) const fn div_rem_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> Option<([Limb; N], [Limb; N], bool)> {
      if $unsigned::is_zero(rhs) {
        return None;
      }
      // `lhs / -1` is `-lhs`. At a partial width `MIN / -1` does not overflow the storage, so the
      // negation at the width detects it; at the full width `div_rem` would not accept it.
      if is_minus_one(rhs) {
        let (quotient, overflow) = overflowing_neg_bits(lhs, bits);
        return Some((quotient, [0; N], overflow));
      }
      let (quotient, remainder) = div_rem(lhs, rhs);
      Some((quotient, remainder, false))
    }

    /// `div_rem_bits` placing working space according to `place`. Requires `bits <= B * N` and
    /// both values within that range.
    pub(crate) fn div_rem_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> Option<([Limb; N], [Limb; N], bool)> {
      if $unsigned::is_zero(rhs) {
        return None;
      }
      if is_minus_one(rhs) {
        let (quotient, overflow) = overflowing_neg_bits(lhs, bits);
        return Some((quotient, [0; N], overflow));
      }
      let (quotient, remainder) = div_rem_at(lhs, rhs, place);
      Some((quotient, remainder, false))
    }

    /// Converts a truncating division `(quotient, remainder, overflow)` to the Euclidean one.
    #[inline]
    const fn finish_div_rem_euclid<const N: usize>(
      rhs: &[Limb; N],
      division: Option<([Limb; N], [Limb; N], bool)>,
    ) -> Option<([Limb; N], [Limb; N], bool)> {
      match division {
        // A negative remainder needs `|rhs| >= 2`, so the quotient one step further from zero and
        // the remainder moved by `|rhs|`, between zero and `|rhs|`, are in range, and the wrapping
        // arithmetic is exact.
        Some((quotient, remainder, _)) if is_negative(&remainder) => Some(if is_negative(rhs) {
          (
            $unsigned::overflowing_add(&quotient, &$unsigned::one()).0,
            $unsigned::overflowing_sub(&remainder, rhs).0,
            false,
          )
        } else {
          (
            $unsigned::overflowing_sub(&quotient, &$unsigned::one()).0,
            $unsigned::overflowing_add(&remainder, rhs).0,
            false,
          )
        }),
        division => division,
      }
    }

    /// The Euclidean quotient and remainder of `lhs / rhs`, the remainder never negative, and
    /// whether the quotient is outside the range of `bits` bits, as [`div_rem_bits`] gives them.
    pub(crate) const fn div_rem_euclid_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> Option<([Limb; N], [Limb; N], bool)> {
      finish_div_rem_euclid(rhs, div_rem_bits(lhs, rhs, bits))
    }

    /// `div_rem_euclid_bits` placing working space according to `place`.
    pub(crate) fn div_rem_euclid_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> Option<([Limb; N], [Limb; N], bool)> {
      finish_div_rem_euclid(rhs, div_rem_bits_at(lhs, rhs, bits, place))
    }

    /// Adjusts a truncating division result to the floor quotient.
    #[inline]
    const fn finish_div_floor<const N: usize>(
      rhs: &[Limb; N],
      division: Option<([Limb; N], [Limb; N], bool)>,
    ) -> Option<([Limb; N], bool)> {
      match division {
        // The quotient rounded toward zero is one above the floor when the remainder, of the sign
        // of `lhs`, differs in sign from `rhs`; then `|rhs| >= 2`, and one less is in range.
        Some((quotient, remainder, _))
          if !$unsigned::is_zero(&remainder) && is_negative(&remainder) != is_negative(rhs) =>
        {
          Some(($unsigned::overflowing_sub(&quotient, &$unsigned::one()).0, false))
        }
        Some((quotient, _, overflow)) => Some((quotient, overflow)),
        None => None,
      }
    }

    /// `lhs / rhs` rounded down, and whether it is outside the range of `bits` bits, as it is only
    /// for `MIN / -1`; or `None` if `rhs` is zero. Requires `bits <= B * N` and both values within
    /// that range.
    pub(crate) const fn div_floor_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> Option<([Limb; N], bool)> {
      finish_div_floor(rhs, div_rem_bits(lhs, rhs, bits))
    }

    /// `div_floor_bits` placing working space according to `place`. Requires `bits <= B * N` and
    /// both values within that range.
    pub(crate) fn div_floor_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> Option<([Limb; N], bool)> {
      finish_div_floor(rhs, div_rem_bits_at(lhs, rhs, bits, place))
    }

    /// Adjusts a truncating division result to the ceiling quotient.
    #[inline]
    const fn finish_div_ceil<const N: usize>(
      rhs: &[Limb; N],
      division: Option<([Limb; N], [Limb; N], bool)>,
    ) -> Option<([Limb; N], bool)> {
      match division {
        // The quotient rounded toward zero is one below the ceiling when the remainder has the
        // sign of `rhs`; then `|rhs| >= 2`, and one more is in range.
        Some((quotient, remainder, _))
          if !$unsigned::is_zero(&remainder) && is_negative(&remainder) == is_negative(rhs) =>
        {
          Some(($unsigned::overflowing_add(&quotient, &$unsigned::one()).0, false))
        }
        Some((quotient, _, overflow)) => Some((quotient, overflow)),
        None => None,
      }
    }

    /// `lhs / rhs` rounded up, and whether it is outside the range of `bits` bits, as it is only
    /// for `MIN / -1`; or `None` if `rhs` is zero. Requires `bits <= B * N` and both values within
    /// that range.
    pub(crate) const fn div_ceil_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> Option<([Limb; N], bool)> {
      finish_div_ceil(rhs, div_rem_bits(lhs, rhs, bits))
    }

    /// `div_ceil_bits` placing working space according to `place`. Requires `bits <= B * N` and
    /// both values within that range.
    pub(crate) fn div_ceil_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> Option<([Limb; N], bool)> {
      finish_div_ceil(rhs, div_rem_bits_at(lhs, rhs, bits, place))
    }

    /// Completes signed `next_multiple_of_bits` from the truncating `remainder` of `lhs / rhs`.
    #[inline]
    const fn finish_next_multiple_of<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      remainder: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], bool) {
      // The remainder of the division rounded toward negative infinity, which has the sign of
      // `rhs`: a remainder of the other sign plus `rhs`, which then differ in sign.
      let differs = !$unsigned::is_zero(remainder) && is_negative(remainder) != is_negative(rhs);
      let rounded = if differs {
        $unsigned::overflowing_add(remainder, rhs).0
      } else {
        *remainder
      };
      if $unsigned::is_zero(&rounded) {
        return (*lhs, false);
      }
      // `rounded` has the sign of `rhs` and a smaller magnitude, so `rhs - rounded` is exact and
      // within the range of `bits` bits.
      overflowing_add_bits(lhs, &$unsigned::overflowing_sub(rhs, &rounded).0, bits)
    }

    /// For a positive `rhs` the smallest multiple of `rhs` at least `lhs`, and for a negative `rhs`
    /// the largest at most `lhs`, wrapped to `bits` bits, and whether it is outside the range of
    /// `bits` bits; or `None` if `rhs` is zero. Requires `bits <= B * N` and both values within
    /// that range.
    pub(crate) const fn next_multiple_of_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> Option<([Limb; N], bool)> {
      if $unsigned::is_zero(rhs) {
        return None;
      }
      // Every value is a multiple of -1, and `MIN / -1` would overflow the division below.
      if is_minus_one(rhs) {
        return Some((*lhs, false));
      }
      let remainder = div_rem(lhs, rhs).1;
      Some(finish_next_multiple_of(lhs, rhs, &remainder, bits))
    }

    /// `next_multiple_of_bits` placing working space according to `place`. Requires `bits <= B * N`
    /// and both values within that range.
    pub(crate) fn next_multiple_of_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> Option<([Limb; N], bool)> {
      if $unsigned::is_zero(rhs) {
        return None;
      }
      if is_minus_one(rhs) {
        return Some((*lhs, false));
      }
      let remainder = div_rem_at(lhs, rhs, place).1;
      Some(finish_next_multiple_of(lhs, rhs, &remainder, bits))
    }

    /// `lhs / rhs` if `rhs` divides `lhs` and the quotient is within the range of `bits` bits, or
    /// `None` if `rhs` is zero, the division leaves a remainder, or `lhs` is `MIN` and `rhs` is -1.
    /// Requires `bits <= B * N` and both values within that range.
    pub(crate) const fn checked_div_exact_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> Option<[Limb; N]> {
      match div_rem_bits(lhs, rhs, bits) {
        Some((quotient, remainder, false)) if $unsigned::is_zero(&remainder) => Some(quotient),
        _ => None,
      }
    }

    /// `checked_div_exact_bits` placing working space according to `place`. Requires
    /// `bits <= B * N` and both values within that range.
    pub(crate) fn checked_div_exact_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> Option<[Limb; N]> {
      match div_rem_bits_at(lhs, rhs, bits, place) {
        Some((quotient, remainder, false)) if $unsigned::is_zero(&remainder) => Some(quotient),
        _ => None,
      }
    }

    /// The quotient of `lhs / rhs` when `rhs` divides `lhs` and the quotient is within the range of
    /// `bits` bits: the lower layer's quotient of the magnitudes, with the sign of the quotient.
    /// For any other pair, a value within that range: `MIN / -1` gives `MIN`. Requires
    /// `bits <= B * N` and both values within that range.
    pub(crate) const fn exact_quotient_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> [Limb; N] {
      let magnitude = $unsigned::exact_quotient(&unsigned_abs(lhs), &unsigned_abs(rhs));
      // The quotient is negative when exactly one operand is. `MIN / -1` keeps the magnitude
      // `2^(bits - 1)` with a positive sign, which the extension to the width wraps to `MIN`.
      let quotient = if is_negative(lhs) != is_negative(rhs) {
        wrapping_neg(&magnitude)
      } else {
        magnitude
      };
      sign_extend(&quotient, bits)
    }

    /// `value >> 1`, an arithmetic shift: the sign bit stays.
    const fn sar1<const N: usize>(value: &[Limb; N]) -> [Limb; N] {
      let mut shifted = $unsigned::shr(value, 1);
      if N > 0 {
        shifted[N - 1] |= value[N - 1] & (1 << (Limb::BITS - 1));
      }
      shifted
    }

    /// `(lhs + rhs) / 2` rounded toward zero, which cannot overflow.
    pub(crate) const fn midpoint<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> [Limb; N] {
      // `lhs + rhs = 2 * (lhs & rhs) + (lhs ^ rhs)`, so this is the floor of the half sum. On
      // values sign-extended from a width, every step stays sign-extended.
      let odd = $unsigned::xor(lhs, rhs);
      let floor = $unsigned::overflowing_add(&$unsigned::and(lhs, rhs), &sar1(&odd)).0;
      // The floor of an odd negative sum is one below the quotient rounded toward zero.
      if is_negative(&floor) && odd[0] & 1 == 1 {
        $unsigned::overflowing_add(&floor, &$unsigned::one()).0
      } else {
        floor
      }
    }

    /// `|lhs - rhs|` as an unsigned integer, which holds it: the difference of two values within
    /// the range of `bits` bits is below `2^bits`.
    pub(crate) const fn abs_diff<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> [Limb; N] {
      if matches!(cmp(lhs, rhs), Ordering::Less) {
        $unsigned::overflowing_sub(rhs, lhs).0
      } else {
        $unsigned::overflowing_sub(lhs, rhs).0
      }
    }

    /// Greatest common divisor of `|lhs|` and `|rhs|` as an unsigned integer, which also holds
    /// `|MIN|`: `0` when both are zero.
    pub(crate) const fn gcd<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> [Limb; N] {
      $unsigned::gcd(&unsigned_abs(lhs), &unsigned_abs(rhs))
    }

    /// Greatest common divisor of `|lhs|` and `|rhs|` as an unsigned integer, placing working space
    /// according to `place`.
    pub(crate) fn gcd_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      place: Work,
    ) -> [Limb; N] {
      $unsigned::gcd_at(&unsigned_abs(lhs), &unsigned_abs(rhs), place)
    }

    /// Least common multiple of `|lhs|` and `|rhs|` as an unsigned integer if it is below
    /// `2^bits`, or `None` if it is `2^bits` or more: `Some(0)` when either operand is zero.
    /// Requires `bits <= B * N` and both values within the range of `bits` bits.
    pub(crate) const fn checked_lcm_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> Option<[Limb; N]> {
      $unsigned::checked_lcm_bits(&unsigned_abs(lhs), &unsigned_abs(rhs), bits)
    }

    /// Least common multiple of `|lhs|` and `|rhs|` as an unsigned integer checked against `bits`
    /// bits, placing working space according to `place`. Requires `bits <= B * N` and both values
    /// within the range of `bits` bits.
    pub(crate) fn checked_lcm_bits_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
      place: Work,
    ) -> Option<[Limb; N]> {
      $unsigned::checked_lcm_bits_at(&unsigned_abs(lhs), &unsigned_abs(rhs), bits, place)
    }

    /// Extended greatest common divisor `(gcd, x, y)` of `lhs` and `rhs`: `gcd` as an unsigned
    /// integer, and `x` and `y` in two's complement over `N` limbs satisfying
    /// `gcd = lhs * x + rhs * y` (and `(0, 0, 0)` when both operands are zero).
    pub(crate) const fn extended_gcd<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
    ) -> ([Limb; N], [Limb; N], [Limb; N]) {
      let (gcd, mut x, mut y) = $unsigned::extended_gcd(&unsigned_abs(lhs), &unsigned_abs(rhs));
      if is_negative(lhs) {
        x = wrapping_neg(&x);
      }
      if is_negative(rhs) {
        y = wrapping_neg(&y);
      }
      (gcd, x, y)
    }

    /// Extended greatest common divisor `(gcd, x, y)` of `lhs` and `rhs`, placing working space
    /// according to `place`.
    pub(crate) fn extended_gcd_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      place: Work,
    ) -> ([Limb; N], [Limb; N], [Limb; N]) {
      let (gcd, mut x, mut y) =
        $unsigned::extended_gcd_at(&unsigned_abs(lhs), &unsigned_abs(rhs), place);
      if is_negative(lhs) {
        x = wrapping_neg(&x);
      }
      if is_negative(rhs) {
        y = wrapping_neg(&y);
      }
      (gcd, x, y)
    }

    /// Virtual view of `|value|` for a two's-complement `&[Limb; N]`, without copying limbs.
    const fn mag_slice<const N: usize>(value: &[Limb; N]) -> $unsigned::MagSlice<'_> {
      if !is_negative(value) {
        return $unsigned::MagSlice {
          limbs: value,
          neg: false,
          first_nz: 0,
          len: $unsigned::significant_limbs(value),
        };
      }
      let mut first_nz = 0;
      while first_nz < N && value[first_nz] == 0 {
        first_nz += 1;
      }
      let mut len = first_nz + 1;
      let mut i = N;
      while i > first_nz + 1 {
        if value[i - 1] != Limb::MAX {
          len = i;
          break;
        }
        i -= 1;
      }
      $unsigned::MagSlice {
        limbs: value,
        neg: true,
        first_nz,
        len,
      }
    }

    /// Exact limbs of working space that `add_mod_in` and `sub_mod_in` use for `lhs`, `rhs` and
    /// nonzero `modulus`.
    const fn add_mod_need(
      lhs: $unsigned::MagSlice<'_>,
      rhs: $unsigned::MagSlice<'_>,
      modulus: $unsigned::MagSlice<'_>,
      t: $unsigned::Thresholds,
    ) -> usize {
      let mn = modulus.len;
      if mn < 2 {
        return 0;
      }
      let lhs_below = matches!($unsigned::cmp_mag(lhs, modulus), Ordering::Less);
      let rhs_below = matches!($unsigned::cmp_mag(rhs, modulus), Ordering::Less);
      let lhs_work = $unsigned::rem_mag_takes_work(lhs, modulus);
      let rhs_work = $unsigned::rem_mag_takes_work(rhs, modulus);
      if rhs_below {
        if lhs_work {
          $unsigned::rem_slice_need(lhs.len, mn, t)
        } else {
          0
        }
      } else if lhs_below {
        if rhs_work {
          $unsigned::rem_slice_need(rhs.len, mn, t)
        } else {
          0
        }
      } else {
        let first = if lhs_work {
          $unsigned::rem_slice_need(lhs.len, mn, t)
        } else {
          0
        };
        let second = mn
          + if rhs_work {
            $unsigned::rem_slice_need(rhs.len, mn, t)
          } else {
            0
          };
        $unsigned::larger(first, second)
      }
    }

    /// Applies `acc = (acc + term) mod modulus` (if `!sub`) or `acc = (acc - term) mod modulus`
    /// (if `sub`) in place on `acc` (`0 <= acc < modulus.len`), where `|term| < |modulus|`.
    const fn apply_below_mag(
      acc: &mut [Limb],
      term: $unsigned::MagSlice<'_>,
      sub: bool,
      modulus: $unsigned::MagSlice<'_>,
    ) {
      if sub {
        if $unsigned::sub_mag_assign(acc, term) {
          let carry = $unsigned::add_mag_assign(acc, modulus);
          debug_assert!(carry, "modular subtraction add-back did not carry");
        }
      } else {
        let carry = $unsigned::add_mag_assign(acc, term);
        if carry || !$unsigned::is_below_mag(acc, modulus) {
          let borrow = $unsigned::sub_mag_assign(acc, modulus);
          debug_assert!(borrow == carry, "modular addition adjustment mismatched");
        }
      }
    }

    /// `lhs + rhs` (or `lhs - rhs` when `is_sub`) modulo `|modulus|` when `add_mod_need` is zero.
    const fn add_sub_mod_short<const N: usize>(
      lhs: $unsigned::MagSlice<'_>,
      rhs: $unsigned::MagSlice<'_>,
      modulus: $unsigned::MagSlice<'_>,
      is_sub: bool,
    ) -> [Limb; N] {
      let mn = modulus.len;
      let mut out = [0; N];
      let out_mn = out.split_at_mut(mn).0;
      if mn == 1 {
        let m0 = modulus.limb(0);
        if m0 > 1 {
          let t = $unsigned::THRESHOLDS;
          $unsigned::signed_residue_into(out_mn, lhs, lhs.neg, modulus, &mut [], t);
          let l0 = out_mn[0];
          $unsigned::signed_residue_into(out_mn, rhs, rhs.neg, modulus, &mut [], t);
          let r0 = out_mn[0];
          out_mn[0] = if is_sub {
            let (diff, borrow) = l0.overflowing_sub(r0);
            if borrow { diff.wrapping_add(m0) } else { diff }
          } else {
            let (sum, carry) = l0.overflowing_add(r0);
            if carry || sum >= m0 {
              sum.wrapping_sub(m0)
            } else {
              sum
            }
          };
        }
        return out;
      }
      if matches!($unsigned::cmp_mag(rhs, modulus), Ordering::Less) {
        $unsigned::signed_residue_into(
          out_mn,
          lhs,
          lhs.neg,
          modulus,
          &mut [],
          $unsigned::THRESHOLDS,
        );
        let sub_rhs = if is_sub { !rhs.neg } else { rhs.neg };
        apply_below_mag(out_mn, rhs, sub_rhs, modulus);
      } else {
        let neg_rhs = if is_sub { !rhs.neg } else { rhs.neg };
        $unsigned::signed_residue_into(
          out_mn,
          rhs,
          neg_rhs,
          modulus,
          &mut [],
          $unsigned::THRESHOLDS,
        );
        apply_below_mag(out_mn, lhs, lhs.neg, modulus);
      }
      out
    }

    /// `lhs + rhs` modulo `|modulus|` when `add_mod_need` is positive, computed in `out` and
    /// `work`.
    const fn add_mod_in<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      work: &mut [Limb],
      t: $unsigned::Thresholds,
    ) -> [Limb; N] {
      let (ml, mr, mm) = (mag_slice(lhs), mag_slice(rhs), mag_slice(modulus));
      let mn = mm.len;
      debug_assert!(
        mn >= 2 && work.len() >= add_mod_need(ml, mr, mm, t),
        "the working space is short"
      );
      let mut out = [0; N];
      let out_mn = out.split_at_mut(mn).0;
      if matches!($unsigned::cmp_mag(mr, mm), Ordering::Less) {
        $unsigned::signed_residue_into(out_mn, ml, ml.neg, mm, work, t);
        apply_below_mag(out_mn, mr, mr.neg, mm);
      } else if matches!($unsigned::cmp_mag(ml, mm), Ordering::Less) {
        $unsigned::signed_residue_into(out_mn, mr, mr.neg, mm, work, t);
        apply_below_mag(out_mn, ml, ml.neg, mm);
      } else {
        $unsigned::signed_residue_into(out_mn, ml, ml.neg, mm, work, t);
        let (rhs_r, rest) = work.split_at_mut(mn);
        $unsigned::signed_residue_into(rhs_r, mr, mr.neg, mm, rest, t);
        let carry = $unsigned::add_n(out_mn, rhs_r);
        if carry || !$unsigned::is_below_mag(out_mn, mm) {
          let borrow = $unsigned::sub_mag_assign(out_mn, mm);
          debug_assert!(borrow == carry, "modular addition adjustment mismatched");
        }
      }
      out
    }

    /// `add_mod_in` with `K` arrays of the storage as its working space, or with the local buffer
    /// for short operands of a wide storage.
    const fn add_mod_on<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      need: usize,
    ) -> [Limb; N] {
      if const { K.saturating_mul(N) > $unsigned::LOCAL_LIMBS } && need <= $unsigned::LOCAL_LIMBS {
        let mut local: [Limb; $unsigned::LOCAL_LIMBS] = [0; $unsigned::LOCAL_LIMBS];
        return add_mod_in(
          lhs,
          rhs,
          modulus,
          local.split_at_mut(need).0,
          $unsigned::THRESHOLDS,
        );
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      add_mod_in(lhs, rhs, modulus, work.as_flattened_mut(), $unsigned::THRESHOLDS)
    }

    /// `lhs + rhs` modulo `|modulus|`, in `0..|modulus|`, or `None` if `modulus` is zero.
    pub(crate) const fn add_mod<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
    ) -> Option<[Limb; N]> {
      let mm = mag_slice(modulus);
      if mm.len == 0 {
        return None;
      }
      let (ml, mr) = (mag_slice(lhs), mag_slice(rhs));
      let need = add_mod_need(ml, mr, mm, $unsigned::THRESHOLDS);
      if need == 0 {
        return Some(add_sub_mod_short(ml, mr, mm, false));
      }
      const {
        assert!(
          $unsigned::add_mod_bound(N, $unsigned::THRESHOLDS)
            <= $unsigned::add_mod_arrays(N).saturating_mul(N)
        )
      };
      Some(if const { $unsigned::add_mod_arrays(N) == 5 } {
        add_mod_on::<N, 5>(lhs, rhs, modulus, need)
      } else {
        add_mod_on::<N, 4>(lhs, rhs, modulus, need)
      })
    }

    /// `lhs + rhs` modulo `|modulus|`, placing working space according to `place`.
    pub(crate) fn add_mod_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      place: Work,
    ) -> Option<[Limb; N]> {
      let mm = mag_slice(modulus);
      if mm.len == 0 {
        return None;
      }
      let (ml, mr) = (mag_slice(lhs), mag_slice(rhs));
      let need = add_mod_need(ml, mr, mm, $unsigned::THRESHOLDS);
      if need == 0 {
        return Some(add_sub_mod_short(ml, mr, mm, false));
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { $unsigned::spills($unsigned::add_mod_arrays(N), N) } {
        const {
          assert!(
            $unsigned::add_mod_bound(N, $unsigned::THRESHOLDS)
              <= $unsigned::add_mod_arrays(N).saturating_mul(N)
          )
        };
        return Some($unsigned::with_work(need, |work| {
          add_mod_in(lhs, rhs, modulus, work, $unsigned::THRESHOLDS)
        }));
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      add_mod(lhs, rhs, modulus)
    }

    /// `lhs - rhs` modulo `|modulus|` when `add_mod_need` is positive, computed in `out` and
    /// `work`.
    const fn sub_mod_in<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      work: &mut [Limb],
      t: $unsigned::Thresholds,
    ) -> [Limb; N] {
      let (ml, mr, mm) = (mag_slice(lhs), mag_slice(rhs), mag_slice(modulus));
      let mn = mm.len;
      debug_assert!(
        mn >= 2 && work.len() >= add_mod_need(ml, mr, mm, t),
        "the working space is short"
      );
      let mut out = [0; N];
      let out_mn = out.split_at_mut(mn).0;
      if matches!($unsigned::cmp_mag(mr, mm), Ordering::Less) {
        $unsigned::signed_residue_into(out_mn, ml, ml.neg, mm, work, t);
        apply_below_mag(out_mn, mr, !mr.neg, mm);
      } else if matches!($unsigned::cmp_mag(ml, mm), Ordering::Less) {
        $unsigned::signed_residue_into(out_mn, mr, !mr.neg, mm, work, t);
        apply_below_mag(out_mn, ml, ml.neg, mm);
      } else {
        $unsigned::signed_residue_into(out_mn, ml, ml.neg, mm, work, t);
        let (rhs_r, rest) = work.split_at_mut(mn);
        $unsigned::signed_residue_into(rhs_r, mr, mr.neg, mm, rest, t);
        if $unsigned::sub_assign(out_mn, rhs_r) {
          let carry = $unsigned::add_mag_assign(out_mn, mm);
          debug_assert!(carry, "modular subtraction add-back did not carry");
        }
      }
      out
    }

    /// `sub_mod_in` with `K` arrays of the storage as its working space, or with the local buffer
    /// for short operands of a wide storage.
    const fn sub_mod_on<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      need: usize,
    ) -> [Limb; N] {
      if const { K.saturating_mul(N) > $unsigned::LOCAL_LIMBS } && need <= $unsigned::LOCAL_LIMBS {
        let mut local: [Limb; $unsigned::LOCAL_LIMBS] = [0; $unsigned::LOCAL_LIMBS];
        return sub_mod_in(
          lhs,
          rhs,
          modulus,
          local.split_at_mut(need).0,
          $unsigned::THRESHOLDS,
        );
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      sub_mod_in(lhs, rhs, modulus, work.as_flattened_mut(), $unsigned::THRESHOLDS)
    }

    /// `lhs - rhs` modulo `|modulus|`, in `0..|modulus|`, or `None` if `modulus` is zero.
    pub(crate) const fn sub_mod<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
    ) -> Option<[Limb; N]> {
      let mm = mag_slice(modulus);
      if mm.len == 0 {
        return None;
      }
      let (ml, mr) = (mag_slice(lhs), mag_slice(rhs));
      let need = add_mod_need(ml, mr, mm, $unsigned::THRESHOLDS);
      if need == 0 {
        return Some(add_sub_mod_short(ml, mr, mm, true));
      }
      const {
        assert!(
          $unsigned::add_mod_bound(N, $unsigned::THRESHOLDS)
            <= $unsigned::add_mod_arrays(N).saturating_mul(N)
        )
      };
      Some(if const { $unsigned::add_mod_arrays(N) == 5 } {
        sub_mod_on::<N, 5>(lhs, rhs, modulus, need)
      } else {
        sub_mod_on::<N, 4>(lhs, rhs, modulus, need)
      })
    }

    /// `lhs - rhs` modulo `|modulus|`, placing working space according to `place`.
    pub(crate) fn sub_mod_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      place: Work,
    ) -> Option<[Limb; N]> {
      let mm = mag_slice(modulus);
      if mm.len == 0 {
        return None;
      }
      let (ml, mr) = (mag_slice(lhs), mag_slice(rhs));
      let need = add_mod_need(ml, mr, mm, $unsigned::THRESHOLDS);
      if need == 0 {
        return Some(add_sub_mod_short(ml, mr, mm, true));
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { $unsigned::spills($unsigned::add_mod_arrays(N), N) } {
        const {
          assert!(
            $unsigned::add_mod_bound(N, $unsigned::THRESHOLDS)
              <= $unsigned::add_mod_arrays(N).saturating_mul(N)
          )
        };
        return Some($unsigned::with_work(need, |work| {
          sub_mod_in(lhs, rhs, modulus, work, $unsigned::THRESHOLDS)
        }));
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      sub_mod(lhs, rhs, modulus)
    }

    /// `-value` modulo `|modulus|` when `!rem_mag_takes_work` holds.
    const fn neg_mod_short<const N: usize>(
      value: $unsigned::MagSlice<'_>,
      modulus: $unsigned::MagSlice<'_>,
    ) -> [Limb; N] {
      let mut out = [0; N];
      $unsigned::signed_residue_into(
        out.split_at_mut(modulus.len).0,
        value,
        !value.neg,
        modulus,
        &mut [],
        $unsigned::THRESHOLDS,
      );
      out
    }

    /// `-value` modulo `|modulus|` when `rem_mag_takes_work` holds, computed in `out` and `work`.
    const fn neg_mod_in<const N: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
      work: &mut [Limb],
      t: $unsigned::Thresholds,
    ) -> [Limb; N] {
      let (mv, mm) = (mag_slice(value), mag_slice(modulus));
      debug_assert!(
        mm.len >= 2 && work.len() >= $unsigned::rem_slice_need(mv.len, mm.len, t),
        "the working space is short"
      );
      let mut out = [0; N];
      $unsigned::signed_residue_into(out.split_at_mut(mm.len).0, mv, !mv.neg, mm, work, t);
      out
    }

    /// `neg_mod_in` with `K` arrays of the storage as its working space, or with the local buffer
    /// for short operands of a wide storage.
    const fn neg_mod_on<const N: usize, const K: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
      need: usize,
    ) -> [Limb; N] {
      if const { K.saturating_mul(N) > $unsigned::LOCAL_LIMBS } && need <= $unsigned::LOCAL_LIMBS {
        let mut local: [Limb; $unsigned::LOCAL_LIMBS] = [0; $unsigned::LOCAL_LIMBS];
        return neg_mod_in(
          value,
          modulus,
          local.split_at_mut(need).0,
          $unsigned::THRESHOLDS,
        );
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      neg_mod_in(value, modulus, work.as_flattened_mut(), $unsigned::THRESHOLDS)
    }

    /// `-value` modulo `|modulus|`, in `0..|modulus|`, or `None` if `modulus` is zero.
    pub(crate) const fn neg_mod<const N: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
    ) -> Option<[Limb; N]> {
      let mm = mag_slice(modulus);
      if mm.len == 0 {
        return None;
      }
      let mv = mag_slice(value);
      if !$unsigned::rem_mag_takes_work(mv, mm) {
        return Some(neg_mod_short(mv, mm));
      }
      let need = $unsigned::rem_slice_need(mv.len, mm.len, $unsigned::THRESHOLDS);
      const {
        assert!(
          $unsigned::neg_mod_bound(N, $unsigned::THRESHOLDS)
            <= $unsigned::neg_mod_arrays(N).saturating_mul(N)
        )
      };
      Some(if const { $unsigned::neg_mod_arrays(N) == 4 } {
        neg_mod_on::<N, 4>(value, modulus, need)
      } else {
        neg_mod_on::<N, 3>(value, modulus, need)
      })
    }

    /// `-value` modulo `|modulus|`, placing working space according to `place`.
    pub(crate) fn neg_mod_at<const N: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
      place: Work,
    ) -> Option<[Limb; N]> {
      let mm = mag_slice(modulus);
      if mm.len == 0 {
        return None;
      }
      let mv = mag_slice(value);
      if !$unsigned::rem_mag_takes_work(mv, mm) {
        return Some(neg_mod_short(mv, mm));
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { $unsigned::spills($unsigned::neg_mod_arrays(N), N) } {
        const {
          assert!(
            $unsigned::neg_mod_bound(N, $unsigned::THRESHOLDS)
              <= $unsigned::neg_mod_arrays(N).saturating_mul(N)
          )
        };
        let need = $unsigned::rem_slice_need(mv.len, mm.len, $unsigned::THRESHOLDS);
        return Some($unsigned::with_work(need, |work| {
          neg_mod_in(value, modulus, work, $unsigned::THRESHOLDS)
        }));
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      neg_mod(value, modulus)
    }

    /// Exact limbs of working space that `mul_mod_in` uses for nonzero operands in a storage of
    /// `n` limbs and a multi-limb modulus (`mn >= 2`).
    const fn mul_mod_need(
      ml: $unsigned::MagSlice<'_>,
      mr: $unsigned::MagSlice<'_>,
      mn: usize,
      n: usize,
      t: $unsigned::Thresholds,
    ) -> usize {
      let pn = ml.len + mr.len;
      let extra_b = if ml.neg && mr.neg && pn > n { mr.len } else { 0 };
      $unsigned::larger(
        pn + extra_b + $unsigned::multiply_need(ml.len, mr.len, t),
        $unsigned::larger(
          $unsigned::rem_wide_total_need(pn, mn, t),
          $unsigned::rem_wide_total_need(pn.saturating_sub(1), mn, t),
        ),
      )
    }

    /// Closed-form bound on `mul_mod_need` for any operands of a storage of `n` limbs: zero up to
    /// one limb (where single-limb moduli take no working space), `3 * n + 1` below the product
    /// and halves thresholds, `5 * n` below `t.division_halves`, and `7 * n` from there.
    const fn mul_mod_bound(n: usize, t: $unsigned::Thresholds) -> usize {
      if n <= 1 {
        0
      } else if n < $unsigned::smaller(t.karatsuba, t.division_halves) {
        n.saturating_mul(3).saturating_add(1)
      } else if n < t.division_halves {
        n.saturating_mul(5)
      } else {
        n.saturating_mul(7)
      }
    }

    /// Working arrays declared by signed `mul_mod` for a storage of `n` limbs.
    const fn mul_mod_arrays(n: usize) -> usize {
      let t = $unsigned::THRESHOLDS;
      if n <= 1 {
        0
      } else if n < $unsigned::smaller(t.karatsuba, t.division_halves) {
        4
      } else if n < t.division_halves {
        5
      } else {
        7
      }
    }

    /// `lhs * rhs` modulo `|modulus|` for nonzero operands and single-limb `|modulus| > 1`.
    const fn mul_mod_one_limb<const N: usize>(
      ml: $unsigned::MagSlice<'_>,
      mr: $unsigned::MagSlice<'_>,
      m0: Limb,
    ) -> [Limb; N] {
      let mut out = [0; N];
      let rem = $unsigned::mul_rem_limb_mag(ml, mr, m0);
      out[0] = if (ml.neg != mr.neg) && rem != 0 {
        m0 - rem
      } else {
        rem
      };
      out
    }

    /// `lhs * rhs` modulo `|modulus|` for nonzero operands and `modulus` of at least two
    /// significant limbs, computed in `out` and `work`.
    const fn mul_mod_in<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      work: &mut [Limb],
      t: $unsigned::Thresholds,
    ) -> [Limb; N] {
      let (ml, mr, mm) = (mag_slice(lhs), mag_slice(rhs), mag_slice(modulus));
      let (la, lb, mn) = (ml.len, mr.len, mm.len);
      debug_assert!(
        la >= 1 && lb >= 1 && mn >= 2 && work.len() >= mul_mod_need(ml, mr, mn, N, t),
        "the working space is short"
      );
      let pn = la + lb;
      let mut out = [0; N];
      {
        let (prod, after_prod) = work.split_at_mut(pn);
        if !ml.neg && !mr.neg {
          $unsigned::multiply(prod, lhs.split_at(la).0, rhs.split_at(lb).0, after_prod, t);
        } else if ml.neg && !mr.neg {
          let l_buf = out.split_at_mut(la).0;
          ml.write_into(l_buf);
          $unsigned::multiply(prod, l_buf, rhs.split_at(lb).0, after_prod, t);
          let mut i = 0;
          while i < la {
            l_buf[i] = 0;
            i += 1;
          }
        } else if !ml.neg && mr.neg {
          let r_buf = out.split_at_mut(lb).0;
          mr.write_into(r_buf);
          $unsigned::multiply(prod, lhs.split_at(la).0, r_buf, after_prod, t);
          let mut i = 0;
          while i < lb {
            r_buf[i] = 0;
            i += 1;
          }
        } else if pn <= N {
          let (l_buf, rest_out) = out.split_at_mut(la);
          let r_buf = rest_out.split_at_mut(lb).0;
          ml.write_into(l_buf);
          mr.write_into(r_buf);
          $unsigned::multiply(prod, l_buf, r_buf, after_prod, t);
          let mut i = 0;
          while i < pn {
            out[i] = 0;
            i += 1;
          }
        } else {
          let l_buf = out.split_at_mut(la).0;
          let (r_buf, scratch) = after_prod.split_at_mut(lb);
          ml.write_into(l_buf);
          mr.write_into(r_buf);
          $unsigned::multiply(prod, l_buf, r_buf, scratch, t);
          let mut i = 0;
          while i < la {
            l_buf[i] = 0;
            i += 1;
          }
        }
      }
      let out_mn = out.split_at_mut(mn).0;
      $unsigned::rem_wide_mag_in(out_mn, work, pn, mm, t);
      if (ml.neg != mr.neg) && $unsigned::slice_significant(out_mn) > 0 {
        let borrow = $unsigned::rsub_mag_assign(out_mn, mm);
        debug_assert!(!borrow, "product remainder exceeded modulus");
      }
      out
    }

    /// `mul_mod_in` with `K` arrays of the storage as its working space, or with the local buffer
    /// for short operands of a wide storage.
    const fn mul_mod_on<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      need: usize,
    ) -> [Limb; N] {
      if const { K.saturating_mul(N) > $unsigned::LOCAL_LIMBS } && need <= $unsigned::LOCAL_LIMBS {
        let mut local: [Limb; $unsigned::LOCAL_LIMBS] = [0; $unsigned::LOCAL_LIMBS];
        return mul_mod_in(
          lhs,
          rhs,
          modulus,
          local.split_at_mut(need).0,
          $unsigned::THRESHOLDS,
        );
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      mul_mod_in(lhs, rhs, modulus, work.as_flattened_mut(), $unsigned::THRESHOLDS)
    }

    /// `lhs * rhs` modulo `|modulus|`, in `0..|modulus|`, or `None` if `modulus` is zero.
    pub(crate) const fn mul_mod<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
    ) -> Option<[Limb; N]> {
      let mm = mag_slice(modulus);
      if mm.len == 0 {
        return None;
      }
      if mm.is_one() {
        return Some([0; N]);
      }
      let (ml, mr) = (mag_slice(lhs), mag_slice(rhs));
      if ml.len == 0 || mr.len == 0 {
        return Some([0; N]);
      }
      if mm.len == 1 {
        return Some(mul_mod_one_limb(ml, mr, mm.limb(0)));
      }
      let need = mul_mod_need(ml, mr, mm.len, N, $unsigned::THRESHOLDS);
      const {
        assert!(mul_mod_bound(N, $unsigned::THRESHOLDS) <= mul_mod_arrays(N).saturating_mul(N))
      };
      Some(if const { mul_mod_arrays(N) == 7 } {
        mul_mod_on::<N, 7>(lhs, rhs, modulus, need)
      } else if const { mul_mod_arrays(N) == 5 } {
        mul_mod_on::<N, 5>(lhs, rhs, modulus, need)
      } else if const { mul_mod_arrays(N) == 4 } {
        mul_mod_on::<N, 4>(lhs, rhs, modulus, need)
      } else {
        [0; N]
      })
    }

    /// `lhs * rhs` modulo `|modulus|`, placing working space according to `place`.
    pub(crate) fn mul_mod_at<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      modulus: &[Limb; N],
      place: Work,
    ) -> Option<[Limb; N]> {
      let mm = mag_slice(modulus);
      if mm.len == 0 {
        return None;
      }
      if mm.is_one() {
        return Some([0; N]);
      }
      let (ml, mr) = (mag_slice(lhs), mag_slice(rhs));
      if ml.len == 0 || mr.len == 0 {
        return Some([0; N]);
      }
      if mm.len == 1 {
        return Some(mul_mod_one_limb(ml, mr, mm.limb(0)));
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { $unsigned::spills(mul_mod_arrays(N), N) } {
        const {
          assert!(mul_mod_bound(N, $unsigned::THRESHOLDS) <= mul_mod_arrays(N).saturating_mul(N))
        };
        let need = mul_mod_need(ml, mr, mm.len, N, $unsigned::THRESHOLDS);
        return Some($unsigned::with_work(need, |work| {
          mul_mod_in(lhs, rhs, modulus, work, $unsigned::THRESHOLDS)
        }));
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      mul_mod(lhs, rhs, modulus)
    }

    /// Multiplicative inverse of signed `v` (`|v| >= 1`) modulo `m` (`m >= 2`) in `u128`, without
    /// working space.
    const fn inv_mod_u128_signed<const N: usize>(
      v: u128,
      v_neg: bool,
      m: u128,
    ) -> Option<[Limb; N]> {
      let r = if v < m { v } else { v % m };
      if r == 0 {
        return None;
      }
      let residue = if v_neg { m - r } else { r };
      $unsigned::inv_mod_u128(residue, m)
    }

    /// Computes the modular inverse of `mv` (`|mv| >= 1`) modulo `mm` (`|mm| >= 2`) into `s0_lm`
    /// (`mm.len` limbs) using `work` of at least `inv_mod_need(mv.len, mm.len, t)` limbs,
    /// returning whether an inverse exists.
    const fn signed_inv_mod_into(
      s0_lm: &mut [Limb],
      mv: $unsigned::MagSlice<'_>,
      mm: $unsigned::MagSlice<'_>,
      work: &mut [Limb],
      t: $unsigned::Thresholds,
    ) -> bool {
      let lm = mm.len;
      debug_assert!(
        mv.len >= 1
          && lm >= 1
          && s0_lm.len() == lm
          && work.len() >= $unsigned::inv_mod_need(mv.len, lm, t),
        "the working space is short"
      );
      $unsigned::signed_residue_into(s0_lm, mv, mv.neg, mm, work, t);
      let bn = $unsigned::slice_significant(s0_lm);
      if bn == 0 {
        return false;
      }
      let (s1, rest) = work.split_at_mut(lm);
      let (a, rest) = rest.split_at_mut(lm + 1);
      let (b, step_work) = rest.split_at_mut(lm);
      let mut i = 0;
      while i < bn {
        b[i] = s0_lm[i];
        s0_lm[i] = 0;
        i += 1;
      }
      while i < lm {
        b[i] = 0;
        i += 1;
      }
      s1[0] = 1;
      let mut i = 1;
      while i < lm {
        s1[i] = 0;
        i += 1;
      }
      mm.write_into(a.split_at_mut(lm).0);
      a[lm] = 0;
      let odd = match $unsigned::lehmer_invert(s0_lm, s1, a, b, step_work, t) {
        Some(odd) => odd,
        None => return false,
      };
      if !odd {
        let borrow = $unsigned::rsub_mag_assign(s0_lm, mm);
        debug_assert!(!borrow, "cosequence exceeded modulus");
      }
      true
    }

    /// Multiplicative inverse of `value` modulo `|modulus|` (`|modulus| > 1`, `value != 0`),
    /// computed in `out` and `work`.
    const fn inv_mod_in<const N: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
      work: &mut [Limb],
      t: $unsigned::Thresholds,
    ) -> Option<[Limb; N]> {
      let (mv, mm) = (mag_slice(value), mag_slice(modulus));
      let mut out = [0; N];
      if signed_inv_mod_into(out.split_at_mut(mm.len).0, mv, mm, work, t) {
        Some(out)
      } else {
        None
      }
    }

    /// `inv_mod_in` with `K` arrays of the storage as its working space, or with the local buffer
    /// for short operands of a wide storage.
    const fn inv_mod_on<const N: usize, const K: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
      need: usize,
    ) -> Option<[Limb; N]> {
      if const { K.saturating_mul(N) > $unsigned::LOCAL_LIMBS } && need <= $unsigned::LOCAL_LIMBS {
        let mut local: [Limb; $unsigned::LOCAL_LIMBS] = [0; $unsigned::LOCAL_LIMBS];
        return inv_mod_in(
          value,
          modulus,
          local.split_at_mut(need).0,
          $unsigned::THRESHOLDS,
        );
      }
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      inv_mod_in(value, modulus, work.as_flattened_mut(), $unsigned::THRESHOLDS)
    }

    /// Multiplicative inverse of `value` modulo `|modulus|`, in `0..|modulus|`: `None` if
    /// `modulus` is zero, `Some(None)` if `gcd(value, |modulus|) != 1`, and `Some(Some(inverse))`
    /// otherwise (`Some(0)` at `|modulus| == 1`).
    pub(crate) const fn inv_mod<const N: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
    ) -> Option<Option<[Limb; N]>> {
      let mm = mag_slice(modulus);
      if mm.len == 0 {
        return None;
      }
      if mm.is_one() {
        return Some(Some([0; N]));
      }
      let mv = mag_slice(value);
      if mv.len == 0 {
        return Some(None);
      }
      if let (Some(v), Some(m)) = (mv.to_u128(), mm.to_u128()) {
        return Some(inv_mod_u128_signed(v, mv.neg, m));
      }
      let need = $unsigned::inv_mod_need(mv.len, mm.len, $unsigned::THRESHOLDS);
      const {
        assert!(
          $unsigned::inv_mod_bound(N, $unsigned::THRESHOLDS)
            <= $unsigned::inv_mod_arrays(N).saturating_mul(N)
        )
      };
      Some(if const { $unsigned::inv_mod_arrays(N) == 10 } {
        inv_mod_on::<N, 10>(value, modulus, need)
      } else if const { $unsigned::inv_mod_arrays(N) == 7 } {
        inv_mod_on::<N, 7>(value, modulus, need)
      } else {
        inv_mod_on::<N, 6>(value, modulus, need)
      })
    }

    /// Multiplicative inverse of `value` modulo `|modulus|`, placing working space according to
    /// `place`.
    pub(crate) fn inv_mod_at<const N: usize>(
      value: &[Limb; N],
      modulus: &[Limb; N],
      place: Work,
    ) -> Option<Option<[Limb; N]>> {
      let mm = mag_slice(modulus);
      if mm.len == 0 {
        return None;
      }
      if mm.is_one() {
        return Some(Some([0; N]));
      }
      let mv = mag_slice(value);
      if mv.len == 0 {
        return Some(None);
      }
      if let (Some(v), Some(m)) = (mv.to_u128(), mm.to_u128()) {
        return Some(inv_mod_u128_signed(v, mv.neg, m));
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { $unsigned::spills($unsigned::inv_mod_arrays(N), N) } {
        const {
          assert!(
            $unsigned::inv_mod_bound(N, $unsigned::THRESHOLDS)
              <= $unsigned::inv_mod_arrays(N).saturating_mul(N)
          )
        };
        let need = $unsigned::inv_mod_need(mv.len, mm.len, $unsigned::THRESHOLDS);
        return Some($unsigned::with_work(need, |work| {
          inv_mod_in(value, modulus, work, $unsigned::THRESHOLDS)
        }));
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      inv_mod(value, modulus)
    }

    /// `|modulus| - 1` (`|modulus| >= 2`) in `N` limbs, without working space.
    const fn mag_minus_one<const N: usize>(mm: $unsigned::MagSlice<'_>) -> [Limb; N] {
      let mut out = [0; N];
      let out_mn = out.split_at_mut(mm.len).0;
      out_mn[0] = 1;
      let borrow = $unsigned::rsub_mag_assign(out_mn, mm);
      debug_assert!(!borrow, "modulus below one");
      out
    }

    /// Exact limbs of working space that signed `pow_mod_in` touches for `|base| >= 2`,
    /// `|exp| >= 1`, and `|modulus| >= 2` with `t_bits` trailing zeros.
    const fn pow_mod_need(
      mb: $unsigned::MagSlice<'_>,
      me: $unsigned::MagSlice<'_>,
      mm: $unsigned::MagSlice<'_>,
      t_bits: u32,
      table_cap_limbs: usize,
      t: $unsigned::Thresholds,
    ) -> usize {
      if mm.len == 0 || mm.is_one() || me.len == 0 || mb.len == 0 || mb.is_one() {
        return 0;
      }
      let mn = mm.len;
      let exp_bits = me.bit_length();
      let mod_bits = mm.bit_length();
      let phase1 = if !me.neg {
        if $unsigned::rem_mag_takes_work(mb, mm) {
          $unsigned::rem_slice_need(mb.len, mn, t)
        } else {
          0
        }
      } else if mb.fits_u128() && mm.fits_u128() {
        0
      } else {
        $unsigned::inv_mod_need(mb.len, mn, t)
      };
      if exp_bits == 1 {
        return phase1;
      }
      if exp_bits == 2 {
        let sq_phase = 2 * mn + $unsigned::square_need_upto(mn, t);
        let mul_phase = 2 * mn + $unsigned::mul_bal_need_upto(mn, t);
        let rem_phase = $unsigned::rem_wide_2mn_upto(mn, t);
        let phase2 = mn + $unsigned::larger(sq_phase, $unsigned::larger(mul_phase, rem_phase));
        return $unsigned::larger(phase1, phase2);
      }
      if t_bits == 0 {
        let mod_extra = if mm.neg { mn } else { 0 };
        let phase2 = mod_extra + $unsigned::power_odd_acc_need(0, exp_bits, mn, table_cap_limbs, t);
        return $unsigned::larger(phase1, phase2);
      }
      let len_two = t_bits.div_ceil(Limb::BITS) as usize;
      if mod_bits == t_bits + 1 {
        let phase2 = $unsigned::power_two_need(exp_bits, len_two, table_cap_limbs, t);
        return $unsigned::larger(phase1, phase2);
      }
      let n_odd = (mod_bits - t_bits).div_ceil(Limb::BITS) as usize;
      let phase2 = n_odd
        + len_two
        + $unsigned::larger(
          $unsigned::power_two_need(exp_bits, len_two, table_cap_limbs, t),
          $unsigned::larger(
            $unsigned::power_odd_acc_need(mn, exp_bits, n_odd, table_cap_limbs, t),
            $unsigned::crt_combine_need(n_odd, len_two, t),
          ),
        );
      $unsigned::larger(phase1, phase2)
    }

    /// `base^exp` modulo `|modulus|` (`|modulus| >= 2`, `|exp| >= 1`), returning `None` when
    /// `exp < 0` and `gcd(base, |modulus|) != 1`.
    const fn pow_mod_in<const N: usize>(
      base: &[Limb; N],
      exp: &[Limb; N],
      modulus: &[Limb; N],
      table_cap_limbs: usize,
      work: &mut [Limb],
      t: $unsigned::Thresholds,
    ) -> Option<[Limb; N]> {
      let (mb, me, mm) = (mag_slice(base), mag_slice(exp), mag_slice(modulus));
      if mb.len == 0 {
        return if me.neg { None } else { Some([0; N]) };
      }
      if mb.is_one() {
        return if !mb.neg || (exp[0] & 1) == 0 {
          Some($unsigned::one())
        } else {
          Some(mag_minus_one(mm))
        };
      }
      let mn = mm.len;
      let exp_bits = me.bit_length();
      let mod_bits = mm.bit_length();
      let t_bits = match lowest_one(modulus) {
        Some(z) => z,
        None => 0,
      };
      debug_assert!(
        exp_bits >= 1
          && mod_bits >= 2
          && work.len() >= pow_mod_need(mb, me, mm, t_bits, table_cap_limbs, t),
        "the working space is short"
      );
      let mut out = [0; N];
      if !me.neg {
        $unsigned::signed_residue_into(out.split_at_mut(mn).0, mb, mb.neg, mm, work, t);
        if exp_bits == 1 {
          return Some(out);
        }
        let rn = $unsigned::slice_significant(out.split_at(mn).0);
        if rn == 0 || (rn == 1 && out[0] == 1) {
          return Some(out);
        }
      } else {
        if let (Some(v), Some(m)) = (mb.to_u128(), mm.to_u128()) {
          match inv_mod_u128_signed::<N>(v, mb.neg, m) {
            Some(inv) => out = inv,
            None => return None,
          }
        } else if !signed_inv_mod_into(out.split_at_mut(mn).0, mb, mm, work, t) {
          return None;
        }
        if exp_bits == 1 {
          return Some(out);
        }
        let rn = $unsigned::slice_significant(out.split_at(mn).0);
        if rn == 1 && out[0] == 1 {
          return Some(out);
        }
      }
      let rn = $unsigned::slice_significant(out.split_at(mn).0);
      if exp_bits == 2 {
        let (b_red, rest) = work.split_at_mut(mn);
        let mut i = 0;
        while i < rn {
          b_red[i] = out[i];
          i += 1;
        }
        let (sq, sq_sc) = rest.split_at_mut(2 * rn);
        $unsigned::square(sq, b_red.split_at(rn).0, sq_sc, t);
        if mn == 1 {
          let prod = $unsigned::MagSlice {
            limbs: rest.split_at(2 * rn).0,
            neg: false,
            first_nz: 0,
            len: $unsigned::slice_significant(rest.split_at(2 * rn).0),
          };
          $unsigned::mag_rem_into(out.split_at_mut(1).0, prod, mm, &mut [], t);
        } else {
          $unsigned::rem_wide_mag_in(out.split_at_mut(mn).0, rest, 2 * rn, mm, t);
        }
        if (exp[0] & 1) == 0 {
          return Some(out);
        }
        let sn = $unsigned::slice_significant(out.split_at(mn).0);
        if sn == 0 {
          return Some(out);
        }
        let (prod, mul_sc) = rest.split_at_mut(sn + rn);
        $unsigned::multiply(prod, out.split_at(sn).0, b_red.split_at(rn).0, mul_sc, t);
        if mn == 1 {
          let prod_mag = $unsigned::MagSlice {
            limbs: rest.split_at(sn + rn).0,
            neg: false,
            first_nz: 0,
            len: $unsigned::slice_significant(rest.split_at(sn + rn).0),
          };
          $unsigned::mag_rem_into(out.split_at_mut(1).0, prod_mag, mm, &mut [], t);
        } else {
          $unsigned::rem_wide_mag_in(out.split_at_mut(mn).0, rest, sn + rn, mm, t);
        }
        return Some(out);
      }
      if t_bits == 0 {
        if mm.neg {
          let (mod_buf, rest) = work.split_at_mut(mn);
          mm.write_into(mod_buf);
          $unsigned::power_odd_mag(
            out.split_at_mut(mn).0,
            false,
            me,
            mod_buf,
            table_cap_limbs,
            rest,
            t,
          );
        } else {
          $unsigned::power_odd_mag(
            out.split_at_mut(mn).0,
            false,
            me,
            modulus.split_at(mn).0,
            table_cap_limbs,
            work,
            t,
          );
        }
        return Some(out);
      }
      let len_two = t_bits.div_ceil(Limb::BITS) as usize;
      if mod_bits == t_bits + 1 {
        $unsigned::power_two_mag(
          out.split_at_mut(len_two).0,
          me,
          t_bits,
          table_cap_limbs,
          work,
          t,
        );
        return Some(out);
      }
      let n_odd = (mod_bits - t_bits).div_ceil(Limb::BITS) as usize;
      let (odd_mod, after_odd) = work.split_at_mut(n_odd);
      let (r2, rest) = after_odd.split_at_mut(len_two);
      mm.shift_right_into(odd_mod, t_bits);
      let mut i = 0;
      while i < len_two {
        r2[i] = if i < rn { out[i] } else { 0 };
        i += 1;
      }
      $unsigned::power_two_mag(r2, me, t_bits, table_cap_limbs, rest, t);
      $unsigned::power_odd_mag(
        out.split_at_mut(mn).0,
        true,
        me,
        odd_mod,
        table_cap_limbs,
        rest,
        t,
      );
      $unsigned::crt_recombine(out.split_at_mut(mn).0, odd_mod, r2, t_bits, rest, t);
      Some(out)
    }

    /// `pow_mod_in` with `A = K + 10` arrays of the storage as its working space (`K` table
    /// arrays), or with the local buffer for short operands of a wide storage.
    const fn pow_mod_on<const N: usize, const A: usize>(
      base: &[Limb; N],
      exp: &[Limb; N],
      modulus: &[Limb; N],
      table_arrays_k: usize,
      need: usize,
    ) -> Option<[Limb; N]> {
      let table_cap_limbs = table_arrays_k.saturating_mul(N);
      if const { A.saturating_mul(N) > $unsigned::LOCAL_LIMBS } && need <= $unsigned::LOCAL_LIMBS {
        let mut local: [Limb; $unsigned::LOCAL_LIMBS] = [0; $unsigned::LOCAL_LIMBS];
        return pow_mod_in(
          base,
          exp,
          modulus,
          table_cap_limbs,
          local.split_at_mut(need).0,
          $unsigned::THRESHOLDS,
        );
      }
      let mut work: [[Limb; N]; A] = [[0; N]; A];
      pow_mod_in(
        base,
        exp,
        modulus,
        table_cap_limbs,
        work.as_flattened_mut(),
        $unsigned::THRESHOLDS,
      )
    }

    /// `base^exp` modulo `|modulus|`, in `0..|modulus|`: `None` if `modulus` is zero, `Some(None)`
    /// if `exp` is negative and `gcd(base, |modulus|) != 1`, and `Some(Some(power))` otherwise
    /// (`Some(0)` at `|modulus| == 1`, `Some(1)` at `exp == 0` when `|modulus| > 1`).
    pub(crate) const fn pow_mod<const N: usize>(
      base: &[Limb; N],
      exp: &[Limb; N],
      modulus: &[Limb; N],
    ) -> Option<Option<[Limb; N]>> {
      let mm = mag_slice(modulus);
      if mm.len == 0 {
        return None;
      }
      if mm.is_one() {
        return Some(Some([0; N]));
      }
      let me = mag_slice(exp);
      if me.len == 0 {
        return Some(Some($unsigned::one()));
      }
      let mb = mag_slice(base);
      if mb.len == 0 {
        return if me.neg {
          Some(None)
        } else {
          Some(Some([0; N]))
        };
      }
      if mb.is_one() {
        return if !mb.neg || (exp[0] & 1) == 0 {
          Some(Some($unsigned::one()))
        } else {
          Some(Some(mag_minus_one(mm)))
        };
      }
      if !me.neg && me.is_one() && !$unsigned::rem_mag_takes_work(mb, mm) {
        let mut out = [0; N];
        $unsigned::signed_residue_into(
          out.split_at_mut(mm.len).0,
          mb,
          mb.neg,
          mm,
          &mut [],
          $unsigned::THRESHOLDS,
        );
        return Some(Some(out));
      }
      if me.neg && me.is_one() && mb.fits_u128() && mm.fits_u128() {
        if let (Some(v), Some(m)) = (mb.to_u128(), mm.to_u128()) {
          return Some(inv_mod_u128_signed(v, mb.neg, m));
        }
      }
      let t_bits = match lowest_one(modulus) {
        Some(z) => z,
        None => 0,
      };
      let k = const { $unsigned::table_arrays(N) };
      let need = pow_mod_need(mb, me, mm, t_bits, k.saturating_mul(N), $unsigned::THRESHOLDS);
      const {
        assert!(
          $unsigned::pow_mod_bound(N, $unsigned::THRESHOLDS)
            <= $unsigned::pow_mod_arrays(N).saturating_mul(N)
        )
      };
      Some(if const { $unsigned::table_arrays(N) == 64 } {
        pow_mod_on::<N, 74>(base, exp, modulus, 64, need)
      } else if const { $unsigned::table_arrays(N) == 32 } {
        pow_mod_on::<N, 42>(base, exp, modulus, 32, need)
      } else if const { $unsigned::table_arrays(N) == 16 } {
        pow_mod_on::<N, 26>(base, exp, modulus, 16, need)
      } else if const { $unsigned::table_arrays(N) == 8 } {
        pow_mod_on::<N, 18>(base, exp, modulus, 8, need)
      } else if const { $unsigned::table_arrays(N) == 4 } {
        pow_mod_on::<N, 14>(base, exp, modulus, 4, need)
      } else if const { $unsigned::table_arrays(N) == 2 } {
        pow_mod_on::<N, 12>(base, exp, modulus, 2, need)
      } else {
        pow_mod_on::<N, 11>(base, exp, modulus, 1, need)
      })
    }

    /// `base^exp` modulo `|modulus|`, placing working space according to `place` (with the heap
    /// window table capped at `16 * TABLE_BUDGET` bytes).
    pub(crate) fn pow_mod_at<const N: usize>(
      base: &[Limb; N],
      exp: &[Limb; N],
      modulus: &[Limb; N],
      place: Work,
    ) -> Option<Option<[Limb; N]>> {
      let mm = mag_slice(modulus);
      if mm.len == 0 {
        return None;
      }
      if mm.is_one() {
        return Some(Some([0; N]));
      }
      let me = mag_slice(exp);
      if me.len == 0 {
        return Some(Some($unsigned::one()));
      }
      let mb = mag_slice(base);
      if mb.len == 0 {
        return if me.neg {
          Some(None)
        } else {
          Some(Some([0; N]))
        };
      }
      if mb.is_one() {
        return if !mb.neg || (exp[0] & 1) == 0 {
          Some(Some($unsigned::one()))
        } else {
          Some(Some(mag_minus_one(mm)))
        };
      }
      if !me.neg && me.is_one() && !$unsigned::rem_mag_takes_work(mb, mm) {
        let mut out = [0; N];
        $unsigned::signed_residue_into(
          out.split_at_mut(mm.len).0,
          mb,
          mb.neg,
          mm,
          &mut [],
          $unsigned::THRESHOLDS,
        );
        return Some(Some(out));
      }
      if me.neg && me.is_one() && mb.fits_u128() && mm.fits_u128() {
        if let (Some(v), Some(m)) = (mb.to_u128(), mm.to_u128()) {
          return Some(inv_mod_u128_signed(v, mb.neg, m));
        }
      }
      let heap = place.is_heap();
      #[cfg(any(feature = "std", feature = "alloc"))]
      if heap && const { $unsigned::spills($unsigned::pow_mod_arrays(N), N) } {
        const {
          assert!(
            $unsigned::pow_mod_bound(N, $unsigned::THRESHOLDS)
              <= $unsigned::pow_mod_arrays(N).saturating_mul(N)
          )
        };
        let t_bits = match lowest_one(modulus) {
          Some(z) => z,
          None => 0,
        };
        let cap_limbs = const { $unsigned::heap_table_limbs($crate::TABLE_BUDGET) };
        let need = pow_mod_need(mb, me, mm, t_bits, cap_limbs, $unsigned::THRESHOLDS);
        return Some($unsigned::with_work(need, |work| {
          pow_mod_in(base, exp, modulus, cap_limbs, work, $unsigned::THRESHOLDS)
        }));
      }
      #[cfg(not(any(feature = "std", feature = "alloc")))]
      let _ = heap;
      pow_mod(base, exp, modulus)
    }

    /// `base^exp` wrapped to `bits` bits, and whether it is outside the range of `bits` bits.
    /// Requires `bits <= B * N` and `base` within that range.
    pub(crate) const fn overflowing_pow_bits<const N: usize>(
      base: &[Limb; N],
      exp: u32,
      bits: u32,
    ) -> ([Limb; N], bool) {
      // No limbs hold zero bits, where `base^0 = 1` overflows.
      if N == 0 {
        return ([0; N], exp == 0);
      }
      // The full width holds one, so a base of magnitude one never overflows on its own square,
      // and the width decides at the end, as for the native integers: one bit, which holds no one,
      // overflows on `(-1)^0` and `(-1)^2` but not on `(-1)^3`.
      let negative = is_negative(base) && exp % 2 == 1;
      let (magnitude, carried) = $unsigned::overflowing_pow(&unsigned_abs(base), exp);
      finish_bits(magnitude, carried, negative, bits)
    }

    /// `base^exp` wrapped to `bits` bits, and whether it is outside the range of `bits` bits,
    /// placing working space according to `place`. Requires `bits <= B * N` and `base` within that
    /// range.
    pub(crate) fn overflowing_pow_bits_at<const N: usize>(
      base: &[Limb; N],
      exp: u32,
      bits: u32,
      place: Work,
    ) -> ([Limb; N], bool) {
      if N == 0 {
        return ([0; N], exp == 0);
      }
      let negative = is_negative(base) && exp % 2 == 1;
      let (magnitude, carried) = $unsigned::overflowing_pow_at(&unsigned_abs(base), exp, place);
      finish_bits(magnitude, carried, negative, bits)
    }

    /// The square root of `value`, rounded down, or `None` if `value` is negative.
    pub(crate) const fn checked_isqrt<const N: usize>(value: &[Limb; N]) -> Option<[Limb; N]> {
      if is_negative(value) {
        None
      } else {
        Some($unsigned::isqrt(value))
      }
    }

    /// The `n`th root of `value`, rounded toward zero, or `None` if `n` is zero or `value` is
    /// negative and `n` even.
    pub(crate) const fn checked_nth_root<const N: usize>(
      value: &[Limb; N],
      n: u32,
    ) -> Option<[Limb; N]> {
      let negative = is_negative(value);
      if n == 0 || (negative && n % 2 == 0) {
        return None;
      }
      // The root of the magnitude, which also holds that of `MIN`, is at most the magnitude, so its
      // negation is in range.
      let root = $unsigned::nth_root(&unsigned_abs(value), n);
      Some(if negative { wrapping_neg(&root) } else { root })
    }

    /// The logarithm of `value` to the base `base`, rounded down, or `None` if `value` is not
    /// positive or `base` is below 2.
    pub(crate) const fn checked_ilog<const N: usize>(
      value: &[Limb; N],
      base: &[Limb; N],
    ) -> Option<u32> {
      if is_negative(value) || is_negative(base) {
        None
      } else {
        $unsigned::checked_ilog(value, base)
      }
    }

    /// The base-2 logarithm of `value` rounded down, or `None` if `value` is not positive.
    pub(crate) const fn checked_ilog2<const N: usize>(value: &[Limb; N]) -> Option<u32> {
      if is_negative(value) {
        None
      } else {
        $unsigned::checked_ilog2(value)
      }
    }

    /// The base-10 logarithm of `value` rounded down, or `None` if `value` is not positive.
    pub(crate) const fn checked_ilog10<const N: usize>(value: &[Limb; N]) -> Option<u32> {
      if is_negative(value) {
        None
      } else {
        $unsigned::checked_ilog10(value)
      }
    }

    /// The unsigned integer `value` in `M` limbs of two's complement, or `None` if it is not
    /// representable.
    pub(crate) const fn checked_from_unsigned<const N: usize, const M: usize>(
      value: &[Limb; N],
    ) -> Option<[Limb; M]> {
      match $unsigned::checked_resize::<N, M>(value) {
        Some(resized) if !is_negative(&resized) => Some(resized),
        _ => None,
      }
    }

    /// `value` as an unsigned integer of `M` limbs, or `None` if it is negative or does not fit.
    pub(crate) const fn checked_to_unsigned<const N: usize, const M: usize>(
      value: &[Limb; N],
    ) -> Option<[Limb; M]> {
      if is_negative(value) {
        None
      } else {
        $unsigned::checked_resize(value)
      }
    }

    /// `lhs & rhs`, limb by limb, as the lower layer computes it: the copies of the signs combine
    /// as the signs do.
    #[inline]
    pub(crate) const fn and<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> [Limb; N] {
      $unsigned::and(lhs, rhs)
    }

    /// `lhs | rhs`, as [`and`] computes it.
    #[inline]
    pub(crate) const fn or<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> [Limb; N] {
      $unsigned::or(lhs, rhs)
    }

    /// `lhs ^ rhs`, as [`and`] computes it.
    #[inline]
    pub(crate) const fn xor<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> [Limb; N] {
      $unsigned::xor(lhs, rhs)
    }

    /// `!value`: every bit flipped, which keeps the copies of the sign, or zero for zero bits.
    /// Requires `bits <= B * N` and `value` within the range of `bits` bits.
    pub(crate) const fn not_bits<const N: usize>(value: &[Limb; N], bits: u32) -> [Limb; N] {
      // Zero bits hold only zero, whose flipped limbs would read as -1.
      if bits == 0 {
        return [0; N];
      }
      $unsigned::xor(value, &[Limb::MAX; N])
    }

    /// `value >> shift`, an arithmetic shift: the bits shifted in copy the sign, and a shift of
    /// `B * N` bits or more leaves the sign alone, 0 or -1.
    pub(crate) const fn sar<const N: usize>(value: &[Limb; N], shift: u32) -> [Limb; N] {
      let fill = if is_negative(value) { Limb::MAX } else { 0 };
      let whole = shift / Limb::BITS;
      // The offset is compared before it is narrowed to `usize`, which can have fewer bits than
      // `u32`.
      if whole as u64 >= N as u64 {
        return [fill; N];
      }
      let limbs = whole as usize;
      let bits = shift % Limb::BITS;
      let mut shifted = [fill; N];
      let mut i = 0;
      while i + limbs < N {
        let source = i + limbs;
        // The limb above the top one reads as a copy of the sign.
        let next = if source + 1 < N { value[source + 1] } else { fill };
        // The shift by `B - bits` would overflow at zero bits, which take nothing from `next`.
        shifted[i] = if bits == 0 {
          value[source]
        } else {
          (value[source] >> bits) | (next << (Limb::BITS - bits))
        };
        i += 1;
      }
      shifted
    }

    /// The number of ones of `value` in `bits` bits, without the copies of the sign above them.
    /// Requires `bits <= B * N`.
    #[inline]
    pub(crate) const fn count_ones_bits<const N: usize>(value: &[Limb; N], bits: u32) -> u32 {
      $unsigned::count_ones(&$unsigned::zero_extend(value, bits))
    }

    /// The number of zeros of `value` from bit `bits - 1` down to its highest one: none for a
    /// negative value, whose bit `bits - 1` is one, and `bits` for zero. Requires `bits <= B * N`
    /// and `value` within the range of `bits` bits.
    pub(crate) const fn leading_zeros_bits<const N: usize>(value: &[Limb; N], bits: u32) -> u32 {
      if is_negative(value) {
        0
      } else {
        $unsigned::leading_zeros_bits(value, bits)
      }
    }

    /// The number of zeros of `value` below its lowest one, or `bits` for zero: a value other than
    /// zero has a one below index `bits`, so the lower layer counts them.
    #[inline]
    pub(crate) const fn trailing_zeros_bits<const N: usize>(value: &[Limb; N], bits: u32) -> u32 {
      $unsigned::trailing_zeros_bits(value, bits)
    }

    /// The number of ones of `value` from bit `bits - 1` down: the leading zeros of the complement
    /// for a negative value, and none for a value at least zero. Requires `bits <= B * N` and
    /// `value` within the range of `bits` bits.
    pub(crate) const fn leading_ones_bits<const N: usize>(value: &[Limb; N], bits: u32) -> u32 {
      if is_negative(value) {
        $unsigned::leading_zeros_bits(&not_bits(value, bits), bits)
      } else {
        0
      }
    }

    /// The number of ones of `value` from bit 0 up, the trailing zeros of its complement: `bits`
    /// for -1. Requires `bits <= B * N` and `value` within the range of `bits` bits.
    #[inline]
    pub(crate) const fn trailing_ones_bits<const N: usize>(value: &[Limb; N], bits: u32) -> u32 {
      $unsigned::trailing_zeros_bits(&not_bits(value, bits), bits)
    }

    /// The index of the highest one of `value` in `bits` bits: the sign bit, `bits - 1`, for a
    /// negative value, or `None` for zero. Requires `value` within the range of `bits` bits.
    pub(crate) const fn highest_one_bits<const N: usize>(
      value: &[Limb; N],
      bits: u32,
    ) -> Option<u32> {
      if is_negative(value) {
        Some(bits - 1)
      } else {
        $unsigned::checked_ilog2(value)
      }
    }

    /// The index of the lowest one of `value`, or `None` for zero, as the lower layer finds it: a
    /// value other than zero has a one below the copies of its sign.
    #[inline]
    pub(crate) const fn lowest_one<const N: usize>(value: &[Limb; N]) -> Option<u32> {
      $unsigned::lowest_one(value)
    }

    /// `value` with only its highest one in `bits` bits: `MIN` for a negative value, whose highest
    /// one is the sign bit, or zero for zero. Requires `bits <= B * N` and `value` within the range
    /// of `bits` bits.
    pub(crate) const fn isolate_highest_one_bits<const N: usize>(
      value: &[Limb; N],
      bits: u32,
    ) -> [Limb; N] {
      if is_negative(value) {
        min_of_bits(bits)
      } else {
        $unsigned::isolate_highest_one_bits(value, bits)
      }
    }

    /// `value` with only its lowest one, sign-extended from `bits` bits: `MIN` for `MIN`, whose
    /// lowest one is the sign bit, or zero for zero. Requires `bits <= B * N` and `value` within
    /// the range of `bits` bits.
    pub(crate) const fn isolate_lowest_one_bits<const N: usize>(
      value: &[Limb; N],
      bits: u32,
    ) -> [Limb; N] {
      match $unsigned::lowest_one(value) {
        Some(index) => sign_extend(&$unsigned::pow2(index), bits),
        None => [0; N],
      }
    }

    /// The `bits` bits of `value` in reverse order, read in two's complement: old bit 0 is the new
    /// sign bit. Requires `bits <= B * N` and `value` within the range of `bits` bits.
    pub(crate) const fn reverse_bits_bits<const N: usize>(
      value: &[Limb; N],
      bits: u32,
    ) -> [Limb; N] {
      let pattern = $unsigned::zero_extend(value, bits);
      sign_extend(&$unsigned::reverse_bits_bits(&pattern, bits), bits)
    }

    /// The `bits` bits of `value` rotated left by `n` places, read in two's complement, so that
    /// the rotation can change the sign. Requires `bits <= B * N` and `value` within the range of
    /// `bits` bits.
    pub(crate) const fn rotate_left_bits<const N: usize>(
      value: &[Limb; N],
      n: u32,
      bits: u32,
    ) -> [Limb; N] {
      let pattern = $unsigned::zero_extend(value, bits);
      sign_extend(&$unsigned::rotate_left_bits(&pattern, n, bits), bits)
    }

    /// The `bits` bits of `value` rotated right by `n` places, read in two's complement, as
    /// [`rotate_left_bits`] reads them.
    pub(crate) const fn rotate_right_bits<const N: usize>(
      value: &[Limb; N],
      n: u32,
      bits: u32,
    ) -> [Limb; N] {
      let pattern = $unsigned::zero_extend(value, bits);
      sign_extend(&$unsigned::rotate_right_bits(&pattern, n, bits), bits)
    }

    /// `value << (rhs % bits)` wrapped to `bits` bits, whose bit `bits - 1` is the new sign, and
    /// whether `rhs >= bits`; zero bits overflow on every amount. Requires `bits <= B * N` and
    /// `value` within the range of `bits` bits.
    pub(crate) const fn overflowing_shl_bits<const N: usize>(
      value: &[Limb; N],
      rhs: u32,
      bits: u32,
    ) -> ([Limb; N], bool) {
      // Zero bits hold only zero, and take no remainder by zero.
      if bits == 0 {
        return ([0; N], true);
      }
      let amount = if rhs < bits { rhs } else { rhs % bits };
      (sign_extend(&$unsigned::shift_left(value, amount), bits), rhs >= bits)
    }

    /// `value >> (rhs % bits)`, an arithmetic shift, and whether `rhs >= bits`, as
    /// [`overflowing_shl_bits`] gives them. Requires `value` within the range of `bits` bits.
    pub(crate) const fn overflowing_shr_bits<const N: usize>(
      value: &[Limb; N],
      rhs: u32,
      bits: u32,
    ) -> ([Limb; N], bool) {
      if bits == 0 {
        return ([0; N], true);
      }
      let amount = if rhs < bits { rhs } else { rhs % bits };
      (sar(value, amount), rhs >= bits)
    }

    /// `value << rhs` wrapped to `bits` bits, which is zero for `rhs >= bits`. Requires
    /// `bits <= B * N`.
    #[inline]
    pub(crate) const fn unbounded_shl_bits<const N: usize>(
      value: &[Limb; N],
      rhs: u32,
      bits: u32,
    ) -> [Limb; N] {
      sign_extend(&$unsigned::shift_left(value, rhs), bits)
    }

    /// `value >> rhs`, an arithmetic shift, which is 0 or -1 for `rhs >= bits`: the bits of
    /// `value` from bit `bits - 1` up already copy the sign, so the width does not change it.
    #[inline]
    pub(crate) const fn unbounded_shr_bits<const N: usize>(
      value: &[Limb; N],
      rhs: u32,
      _bits: u32,
    ) -> [Limb; N] {
      sar(value, rhs)
    }

    /// `value << rhs` if every bit that the shift moves out of `bits` bits, and the new bit
    /// `bits - 1`, equal the sign, so that `>> rhs` gives `value` back, or `None` otherwise.
    /// Requires `bits <= B * N` and `value` within the range of `bits` bits.
    pub(crate) const fn shl_exact_bits<const N: usize>(
      value: &[Limb; N],
      rhs: u32,
      bits: u32,
    ) -> Option<[Limb; N]> {
      // `rhs` below the leading zeros or ones keeps the sign and every bit above it, so the shifted
      // limbs hold the copies of the sign above the width; and `rhs < bits`.
      if rhs < leading_zeros_bits(value, bits) || rhs < leading_ones_bits(value, bits) {
        Some($unsigned::shift_left(value, rhs))
      } else {
        None
      }
    }

    /// `value >> rhs`, an arithmetic shift, if `rhs < bits` and the shift moves no one out, so
    /// that `<< rhs` gives `value` back, or `None` otherwise. Requires `value` within the range of
    /// `bits` bits.
    pub(crate) const fn shr_exact_bits<const N: usize>(
      value: &[Limb; N],
      rhs: u32,
      bits: u32,
    ) -> Option<[Limb; N]> {
      if rhs < bits && rhs <= trailing_zeros_bits(value, bits) {
        Some(sar(value, rhs))
      } else {
        None
      }
    }

    /// The `bits` bits of `value`, its two's complement, as an unsigned pattern of `bits` bits.
    /// Requires `bits <= B * N`.
    #[inline]
    pub(crate) const fn cast_unsigned_bits<const N: usize>(
      value: &[Limb; N],
      bits: u32,
    ) -> [Limb; N] {
      $unsigned::zero_extend(value, bits)
    }

    /// `value` as an unsigned integer of `bits` bits, or zero if `value` is negative, which is
    /// when bit `bits - 1` is set. Requires `bits <= B * N` and `value` within the range of `bits`
    /// bits.
    pub(crate) const fn saturating_cast_unsigned_bits<const N: usize>(
      value: &[Limb; N],
      bits: u32,
    ) -> [Limb; N] {
      if bit(value, bits.wrapping_sub(1), bits) {
        // A negative value saturates to zero.
        [0; N]
      } else {
        cast_unsigned_bits(value, bits)
      }
    }

    /// The bit at `index` of `value`, or `false` for `index >= bits`, which reads no copy of the
    /// sign. Requires `bits <= B * N`.
    #[inline]
    pub(crate) const fn bit<const N: usize>(value: &[Limb; N], index: u32, bits: u32) -> bool {
      $unsigned::bit(value, index, bits)
    }

    /// `value` with the bit at `index` set if `set`, and cleared otherwise, sign-extended from
    /// `bits` bits, so that a change of the sign bit changes its copies, or `None` for
    /// `index >= bits`. Requires `bits <= B * N` and `value` within the range of `bits` bits.
    pub(crate) const fn with_bit<const N: usize>(
      value: &[Limb; N],
      index: u32,
      set: bool,
      bits: u32,
    ) -> Option<[Limb; N]> {
      match $unsigned::with_bit(value, index, set, bits) {
        Some(changed) => Some(sign_extend(&changed, bits)),
        None => None,
      }
    }

    /// The 64-bit word at `index` of `value` in two's complement, its bits from `64 * index` to
    /// `64 * index + 63`, as the lower layer's `extended_word` gives it: copies of the sign beyond
    /// the limbs.
    #[inline]
    pub(crate) const fn word<const N: usize>(value: &[Limb; N], index: usize) -> u64 {
      let fill = if is_negative(value) { Limb::MAX } else { 0 };
      $unsigned::extended_word(value, index, fill)
    }

    /// Compares `value` with `rhs`, as integers: a negative `value` is below every `rhs`.
    #[inline]
    pub(crate) const fn compare_u128<const N: usize>(value: &[Limb; N], rhs: u128) -> Ordering {
      if is_negative(value) {
        Ordering::Less
      } else {
        $unsigned::compare_u128(value, rhs)
      }
    }

    /// Compares `value` with `rhs`, as integers: `value` compares as an `i128` if its bits from
    /// index 127 up copy its sign, and is otherwise below every `rhs` if negative and above every
    /// `rhs` if not.
    pub(crate) const fn compare_i128<const N: usize>(value: &[Limb; N], rhs: i128) -> Ordering {
      let negative = is_negative(value);
      let fill = if negative { Limb::MAX } else { 0 };
      match $unsigned::low_u128(value, fill) {
        // The limbs above the low 128 bits and bit 127 copy the sign: an `i128` holds the value.
        (low, true) if ((low as i128) < 0) == negative => order::cmp_i128(low as i128, rhs),
        _ if negative => Ordering::Less,
        _ => Ordering::Greater,
      }
    }

    /// The bits of the float of `format` nearest to `value`, ties to even, or of the infinity of
    /// its sign beyond the range of the float, as the lower layer's `magnitude_float_bits` gives
    /// them for the magnitude and the sign of `value`: zero is `+0.0`.
    #[inline]
    pub(crate) const fn float_bits<const N: usize>(value: &[Limb; N], format: FloatFormat) -> u64 {
      $unsigned::magnitude_float_bits(&unsigned_abs(value), is_negative(value), format)
    }

    /// `rounded`, a float rounded to an integer, as a value of `bits` bits in two's complement, or
    /// the error of a value outside their range: `NegOverflow` below `-2^(bits - 1)`, and
    /// `PosOverflow` above `2^(bits - 1) - 1`. Requires `bits <= B * N`.
    pub(crate) const fn place_magnitude<const N: usize>(
      rounded: Rounded,
      bits: u32,
    ) -> Result<[Limb; N], FromFloatError> {
      match float::check_range(rounded, bits, true) {
        Ok(()) => {
          // The magnitude is at most `2^(bits - 1)`, so its negation holds copies of its sign from
          // bit `bits - 1` up, as a value of `bits` bits does.
          let magnitude =
            $unsigned::shift_left(&$unsigned::from_u64(rounded.significand), rounded.shift);
          Ok(if rounded.negative {
            wrapping_neg(&magnitude)
          } else {
            magnitude
          })
        }
        Err(error) => Err(error),
      }
    }

    /// The integer in `bytes`, least significant byte first, or most significant first if
    /// `big_endian`, in two's complement of `8 * bytes.len()` bits, as a value of `bits` bits, or
    /// `None` if it is outside their range, whatever the number of bytes. No bytes are zero, and
    /// zero bits hold only zero. Requires `bits <= B * N`.
    pub(crate) const fn checked_read_bytes<const N: usize>(
      bytes: &[u8],
      big_endian: bool,
      bits: u32,
    ) -> Option<[Limb; N]> {
      if slice::fits_bits(bytes, big_endian, bits, true) {
        let fill = slice::fill(bytes, big_endian, true);
        Some($unsigned::read_bytes(bytes, big_endian, fill))
      } else {
        None
      }
    }

    /// The integer in `bytes`, read as [`checked_read_bytes`] reads it, reduced modulo `2^bits`
    /// into the range of `bits` bits, or zero for zero bits. Requires `bits <= B * N`.
    #[inline]
    pub(crate) const fn wrapping_read_bytes<const N: usize>(
      bytes: &[u8],
      big_endian: bool,
      bits: u32,
    ) -> [Limb; N] {
      let fill = slice::fill(bytes, big_endian, true);
      sign_extend(&$unsigned::read_bytes(bytes, big_endian, fill), bits)
    }

    /// The integer in `bytes`, read as [`checked_read_bytes`] reads it, or the bound of the range
    /// of `bits` bits that it passes: the smallest value below the range, which only a negative
    /// integer is, and the largest above it. Requires `bits <= B * N`.
    pub(crate) const fn saturating_read_bytes<const N: usize>(
      bytes: &[u8],
      big_endian: bool,
      bits: u32,
    ) -> [Limb; N] {
      match checked_read_bytes(bytes, big_endian, bits) {
        Some(value) => value,
        None if slice::fill(bytes, big_endian, true) != 0 => min_of_bits(bits),
        None => max_of_bits(bits),
      }
    }

    /// Bits `start..start + bits` of `source` in two's complement, sign-extended to `N` limbs,
    /// or zero at zero bits: bit `start + k` of `source` becomes bit `k`, and bit `bits - 1` is
    /// copied above it. Requires `bits <= B * N` and `start + bits <= 128`.
    #[inline]
    pub(crate) const fn extract_bits<const N: usize>(
      source: u128,
      start: u32,
      bits: u32,
    ) -> [Limb; N] {
      wrapping_read_bytes(&source.unbounded_shr(start).to_le_bytes(), false, bits)
    }

    /// The low `bits / 8` bytes of `value` in reverse order, read in two's complement: the old
    /// low byte holds the new sign bit. Requires `bits` to be a multiple of 8, `bits <= B * N` and
    /// `value` within the range of `bits` bits.
    #[inline]
    pub(crate) const fn swap_bytes_bits<const N: usize>(value: &[Limb; N], bits: u32) -> [Limb; N] {
      let pattern = $unsigned::zero_extend(value, bits);
      sign_extend(&$unsigned::swap_bytes_bits(&pattern, bits), bits)
    }

    /// The integer in `limbs`, least significant limb first, in two's complement of the bits of
    /// its limbs, as a value of `bits` bits, or `None` if it is outside their range, whatever the
    /// number of limbs. No limbs are zero, and zero bits hold only zero. Requires `bits <= B * N`.
    pub(crate) const fn checked_read_limbs<const N: usize>(
      limbs: &[Limb],
      bits: u32,
    ) -> Option<[Limb; N]> {
      if $unsigned::limbs_fit_bits(limbs, bits, true) {
        Some($unsigned::read_limbs(limbs, $unsigned::limbs_fill(limbs, true)))
      } else {
        None
      }
    }

    /// The integer in `limbs`, read as [`checked_read_limbs`] reads it, reduced modulo `2^bits`
    /// into the range of `bits` bits, or zero for zero bits. Requires `bits <= B * N`.
    #[inline]
    pub(crate) const fn wrapping_read_limbs<const N: usize>(
      limbs: &[Limb],
      bits: u32,
    ) -> [Limb; N] {
      let fill = $unsigned::limbs_fill(limbs, true);
      sign_extend(&$unsigned::read_limbs(limbs, fill), bits)
    }

    /// The integer in `limbs`, read as [`checked_read_limbs`] reads it, or the bound of the range
    /// of `bits` bits that it passes: the smallest value below the range, which only a negative
    /// integer is, and the largest above it. Requires `bits <= B * N`.
    pub(crate) const fn saturating_read_limbs<const N: usize>(
      limbs: &[Limb],
      bits: u32,
    ) -> [Limb; N] {
      match checked_read_limbs(limbs, bits) {
        Some(value) => value,
        None if $unsigned::limbs_fill(limbs, true) != 0 => min_of_bits(bits),
        None => max_of_bits(bits),
      }
    }
  };
}

pub(crate) use limb_layer;

#[cfg(test)]
pub(super) mod tests;
