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
    struct Thresholds {
      karatsuba: usize,
      square_karatsuba: usize,
      low_product: usize,
      toom4: usize,
      square_toom4: usize,
      toom3: usize,
      square_toom3: usize,
      division_halves: usize,
      hensel_halves: usize,
    }

    /// The thresholds of this limb type: a limb of 128 bits costs four products of 64-bit limbs,
    /// so it takes half the limbs, the same bits, and a narrower limb the same limbs as one of 64
    /// bits.
    const THRESHOLDS: Thresholds = if Limb::BITS == 128 {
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
      }
    };

    /// Thresholds that keep every kernel on its basecase path without recursion scratch.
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
    };

    /// Returns `true` if `k` contiguous arrays of `n` limbs fit in one target object
    /// (`k * n * LIMB_BYTES <= isize::MAX as usize`).
    #[cfg(not(target_pointer_width = "16"))]
    const fn arrays_fit_object(k: usize, n: usize) -> bool {
      match k.checked_mul(n) {
        Some(limbs) => match limbs.checked_mul(LIMB_BYTES) {
          Some(bytes) => bytes <= isize::MAX as usize,
          None => false,
        },
        None => false,
      }
    }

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
    const fn significant_limbs<const N: usize>(value: &[Limb; N]) -> usize {
      match top_limb(value) {
        Some(i) => i + 1,
        None => 0,
      }
    }

    /// The larger of `a` and `b`: `Ord::max` is not `const`.
    const fn larger(a: usize, b: usize) -> usize {
      if a > b { a } else { b }
    }

    /// The smaller of `a` and `b`: `Ord::min` is not `const`.
    const fn smaller(a: usize, b: usize) -> usize {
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
    const fn add_n(acc: &mut [Limb], x: &[Limb]) -> bool {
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
    const fn sub_assign(acc: &mut [Limb], x: &[Limb]) -> bool {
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
    const fn multiply(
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
    const fn multiply_need(an: usize, bn: usize, t: Thresholds) -> usize {
      let (an, bn) = if an < bn { (bn, an) } else { (an, bn) };
      if bn < t.karatsuba {
        0
      } else if an >= t.toom4 && bn > an.div_ceil(4).saturating_mul(3) {
        let k = an.div_ceil(4);
        let s = an - 3 * k;
        let tb = bn - 3 * k;
        let recursive = larger(
          larger(k.saturating_add(1), multiply_need(k + 1, k + 1, t)),
          larger(multiply_need(k, k, t), multiply_need(s, tb, t)),
        );
        k.saturating_mul(8)
          .saturating_add(8)
          .saturating_add(recursive)
      } else if an >= t.toom3 && bn > an.div_ceil(3).saturating_mul(2) {
        let k = an.div_ceil(3);
        let s = an - 2 * k;
        let tb = bn - 2 * k;
        let recursive = larger(
          multiply_need(k + 1, k + 1, t),
          larger(multiply_need(k, k, t), multiply_need(s, tb, t)),
        );
        k.saturating_mul(6)
          .saturating_add(6)
          .saturating_add(recursive)
      } else if bn > an.div_ceil(2) {
        let n = an - an / 2;
        let s = an / 2;
        let tb = bn - n;
        n.saturating_mul(2)
          .saturating_add(larger(multiply_need(n, n, t), multiply_need(s, tb, t)))
      } else {
        let mut need = multiply_need(bn, bn, t);
        if an >= bn.saturating_mul(2) {
          need = larger(
            need,
            bn.saturating_mul(2)
              .saturating_add(multiply_need(bn, bn, t)),
          );
        }
        let r = an % bn;
        if r > 0 {
          need = larger(
            need,
            r.saturating_add(bn)
              .saturating_add(multiply_need(bn, r, t)),
          );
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
    const fn square(rp: &mut [Limb], ap: &[Limb], scratch: &mut [Limb], t: Thresholds) {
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
          larger(k.saturating_add(1), square_need(k + 1, t)),
          larger(square_need(k, t), square_need(s, t)),
        );
        k.saturating_mul(8)
          .saturating_add(8)
          .saturating_add(recursive)
      } else if n >= t.square_toom3 {
        let k = n.div_ceil(3);
        let s = n - 2 * k;
        let recursive = larger(
          square_need(k + 1, t),
          larger(square_need(k, t), square_need(s, t)),
        );
        k.saturating_mul(6)
          .saturating_add(6)
          .saturating_add(recursive)
      } else {
        let h = n - n / 2;
        h.saturating_mul(2)
          .saturating_add(larger(square_need(h, t), square_need(n / 2, t)))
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
      let n64 = n as u64;
      let split = if n64 < (t.karatsuba as u64).saturating_mul(36) / 25 {
        n / 2
      } else if n64 < (t.toom3 as u64).saturating_mul(36) / 25 {
        (n64 * 11 / 36) as usize
      } else if n64 < (t.toom4 as u64).saturating_mul(40) / 31 {
        (n64 * 9 / 40) as usize
      } else {
        (n64 * 7 / 39) as usize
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
          n2.saturating_mul(2)
            .saturating_add(multiply_need(n2, n2, t)),
          n1.saturating_add(low_product_need(n1, t)),
        )
      }
    }

    /// Adds the low `rp.len()` limbs of `a_full[..tail_len] * bp[..rp.len()]` into `rp`, choosing
    /// zero-scratch schoolbook rows for short tails, rectangular `multiply` when its workspace is
    /// smaller than `low_product`, and Mulders `low_product` otherwise. Requires
    /// `1 <= tail_len <= rp.len()`, `a_full.len() == rp.len()`, `bp.len() == rp.len()`, and
    /// `scratch` holding at least `add_low_tail_need(rp.len(), tail_len, t)` limbs.
    const fn add_low_tail(
      rp: &mut [Limb],
      a_full: &[Limb],
      tail_len: usize,
      bp: &[Limb],
      scratch: &mut [Limb],
      t: Thresholds,
    ) {
      let len = rp.len();
      debug_assert!(
        tail_len >= 1 && tail_len <= len && a_full.len() == len && bp.len() == len,
        "invalid low tail lengths"
      );
      if tail_len < t.karatsuba || len < t.low_product {
        let mut i = 0;
        while i < tail_len {
          mul_limb_add(part_mut(rp, i, len - i), bp.split_at(len - i).0, a_full[i]);
          i += 1;
        }
        return;
      }
      let rect_need = tail_len
        .saturating_add(len)
        .saturating_add(multiply_need(len, tail_len, t));
      let low_need = len.saturating_add(low_product_need(len, t));
      if rect_need < low_need {
        let (prod, rest) = scratch.split_at_mut(tail_len + len);
        multiply(prod, bp, a_full.split_at(tail_len).0, rest, t);
        add_n(rp, prod.split_at(len).0);
      } else {
        let (low, rest) = scratch.split_at_mut(len);
        low_product(low, a_full, bp, rest, t);
        add_n(rp, low);
      }
    }

    /// At least the scratch limbs that `add_low_tail` touches for `len` result limbs and
    /// `tail_len` significant limbs in the first operand (`1 <= tail_len <= len`).
    const fn add_low_tail_need(len: usize, tail_len: usize, t: Thresholds) -> usize {
      if tail_len < t.karatsuba || len < t.low_product {
        0
      } else {
        let rect_need = tail_len
          .saturating_add(len)
          .saturating_add(multiply_need(len, tail_len, t));
        let low_need = len.saturating_add(low_product_need(len, t));
        smaller(rect_need, low_need)
      }
    }

    /// The low `rp.len()` limbs of `a_full[..an] * bp` by multiplying `bp` by pieces of `a_full`,
    /// where `a_full` has `rp.len()` limbs with zeros above `an`. Requires `bp.len() >= 1`,
    /// `2 * bp.len() <= rp.len()`, `bp.len() <= an <= rp.len()`, `an + bp.len() >= rp.len() + 2`,
    /// `rp` initially zeroed, and `scratch` holding at least
    /// `low_product_pieces_need(rp.len(), an, bp.len(), t)` limbs.
    const fn low_product_pieces(
      rp: &mut [Limb],
      a_full: &[Limb],
      an: usize,
      bp: &[Limb],
      scratch: &mut [Limb],
      t: Thresholds,
    ) {
      let (n, bn) = (rp.len(), bp.len());
      debug_assert!(
        bn >= 1
          && bn.saturating_mul(2) <= n
          && bn <= an
          && an <= n
          && a_full.len() == n
          && an.saturating_add(bn) >= n.saturating_add(2),
        "invalid piecewise low product lengths"
      );
      multiply(rp.split_at_mut(2 * bn).0, a_full.split_at(bn).0, bp, scratch, t);
      let mut off = bn;
      while n - off >= 2 * bn {
        let (prod, rest) = scratch.split_at_mut(2 * bn);
        multiply(prod, bp, part(a_full, off, bn), rest, t);
        let top = part_mut(rp, off + bn, bn);
        let mut i = 0;
        while i < bn {
          top[i] = prod[bn + i];
          i += 1;
        }
        let carry = add_assign(part_mut(rp, off, 2 * bn), prod.split_at(bn).0);
        debug_assert!(!carry, "piecewise low product carried past chunk");
        off += bn;
      }
      // `an + bn >= n + 2` ensures `an > n - bn >= off`, and `bn <= n - off < 2 * bn`.
      let rem = n - off;
      if rem == bn {
        add_low_tail(
          part_mut(rp, off, bn),
          part(a_full, off, bn),
          an - off,
          bp,
          scratch,
          t,
        );
      } else {
        let lo_len = smaller(bn, an - off);
        debug_assert!(bn + lo_len > rem, "tail product shorter than remainder");
        {
          let (prod, rest) = scratch.split_at_mut(lo_len + bn);
          multiply(prod, bp, part(a_full, off, lo_len), rest, t);
          let top = part_mut(rp, off + bn, rem - bn);
          let mut i = 0;
          while i < rem - bn {
            top[i] = prod[bn + i];
            i += 1;
          }
          add_assign(part_mut(rp, off, rem), prod.split_at(bn).0);
        }
        if an > off + bn {
          let hi_rem = rem - bn;
          add_low_tail(
            part_mut(rp, off + bn, hi_rem),
            part(a_full, off + bn, hi_rem),
            an - (off + bn),
            bp.split_at(hi_rem).0,
            scratch,
            t,
          );
        }
      }
    }

    /// At least the scratch limbs that `low_product_pieces` touches for a low product of `n`
    /// limbs of operands with `an` and `bn` significant limbs (`an >= bn`, `2 * bn <= n`,
    /// `an + bn >= n + 2`).
    const fn low_product_pieces_need(n: usize, an: usize, bn: usize, t: Thresholds) -> usize {
      let mut need = multiply_need(bn, bn, t);
      if n >= bn.saturating_mul(3) {
        need = larger(
          need,
          bn.saturating_mul(2)
            .saturating_add(multiply_need(bn, bn, t)),
        );
      }
      let r = n % bn;
      if r == 0 {
        let off = n - bn;
        need = larger(need, add_low_tail_need(bn, an - off, t));
      } else {
        let off = n - bn - r;
        let lo_len = smaller(bn, an - off);
        need = larger(
          need,
          lo_len
            .saturating_add(bn)
            .saturating_add(multiply_need(bn, lo_len, t)),
        );
        if an > off + bn {
          need = larger(need, add_low_tail_need(r, an - (off + bn), t));
        }
      }
      need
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

    /// `lhs * rhs` modulo `2^(B * N)` written into zeroed `product`, returning whether the
    /// product is `2^(B * N)` or more, by one row of limb products for each of the `la`
    /// significant limbs of `lhs` over the `lb` of `rhs`, each row stopping at the top limb.
    /// Requires `product` to be zeroed and `la` and `lb` to be the significant limbs.
    const fn overflowing_mul_rows_into<const N: usize>(
      product: &mut [Limb; N],
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
    ) -> bool {
      // The top limbs' product lands at `la + lb - 2`, past the top limb from `la + lb >= N + 2`.
      // A zero operand never gets there: neither length passes `N`.
      let mut overflow = la.saturating_add(lb) >= N.saturating_add(2);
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
      overflow
    }

    /// The limbs of working space that `overflowing_mul_in` uses for operands of `la` and `lb`
    /// significant limbs in a storage of `n` limbs: the scratch of their product where it fits;
    /// one limb more than the storage and the scratch where the product has `n + 1` limbs; the
    /// piecewise low product's scratch where it overflows and the shorter operand is at most half
    /// the storage; and the full-width low product's scratch otherwise.
    const fn overflowing_mul_need(la: usize, lb: usize, n: usize, t: Thresholds) -> usize {
      let sum = la.saturating_add(lb);
      if sum <= n {
        multiply_need(la, lb, t)
      } else if sum == n.saturating_add(1) {
        n.saturating_add(1).saturating_add(multiply_need(la, lb, t))
      } else {
        let (an, bn) = if la < lb { (lb, la) } else { (la, lb) };
        if bn.saturating_mul(2) <= n {
          low_product_pieces_need(n, an, bn, t)
        } else {
          let full_need = sum.saturating_add(multiply_need(la, lb, t));
          let low_need = low_product_need(n, t);
          smaller(full_need, low_need)
        }
      }
    }

    /// At least the limbs that `overflowing_mul_in` uses for any operands of a storage of `n`
    /// limbs: none below the Karatsuba threshold, and four times `n` from it. A closed form; it
    /// saturates.
    #[cfg(any(test, not(target_pointer_width = "16")))]
    const fn overflowing_mul_bound(n: usize, t: Thresholds) -> usize {
      if n < t.karatsuba {
        0
      } else {
        n.saturating_mul(4)
      }
    }

    /// The arrays of the storage that `overflowing_mul` declares: none below the Karatsuba
    /// threshold, where every product takes rows, and four from it, which hold
    /// `overflowing_mul_bound`.
    #[cfg(any(test, not(target_pointer_width = "16")))]
    const fn overflowing_mul_arrays(n: usize) -> usize {
      if n < THRESHOLDS.karatsuba { 0 } else { 4 }
    }

    /// `lhs * rhs` modulo `2^(B * N)` written into zeroed `product`, returning whether the
    /// product is `2^(B * N)` or more, with `work` holding at least
    /// `overflowing_mul_need(la, lb, N, t)` limbs, written before they are read. Requires `product`
    /// to be zeroed and `la` and `lb`, the significant limbs, to be one or more. The flag comes
    /// from the lengths or from the exact product, never from carries.
    const fn overflowing_mul_in_into<const N: usize>(
      product: &mut [Limb; N],
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
      work: &mut [Limb],
      t: Thresholds,
    ) -> bool {
      debug_assert!(
        work.len() >= overflowing_mul_need(la, lb, N, t),
        "the working space is short"
      );
      let (ap, bp) = (lhs.split_at(la).0, rhs.split_at(lb).0);
      let sum = la.saturating_add(lb);
      if sum <= N {
        multiply(product.split_at_mut(la + lb).0, ap, bp, work, t);
        false
      } else if sum == N.saturating_add(1) {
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
        // limbs are the low product of the two operands. Multiply by pieces of the longer operand
        // when the shorter one is at most half the storage instead of padding to full width.
        let (a_full, an, b_full, bn) = if la < lb {
          (rhs, lb, lhs, la)
        } else {
          (lhs, la, rhs, lb)
        };
        if bn.saturating_mul(2) <= N {
          low_product_pieces(product, a_full, an, b_full.split_at(bn).0, work, t);
        } else if sum.saturating_add(multiply_need(la, lb, t)) < low_product_need(N, t) {
          let (wide, scratch) = work.split_at_mut(sum);
          multiply(wide, ap, bp, scratch, t);
          let mut i = 0;
          while i < N {
            product[i] = wide[i];
            i += 1;
          }
        } else {
          low_product(product, lhs, rhs, work, t);
        }
        true
      }
    }

    /// `overflowing_mul_in_into` returning the product array and overflow flag.
    #[cfg(test)]
    const fn overflowing_mul_in<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
      work: &mut [Limb],
      t: Thresholds,
    ) -> ([Limb; N], bool) {
      let mut product = [0; N];
      let overflow = overflowing_mul_in_into(&mut product, lhs, rhs, la, lb, work, t);
      (product, overflow)
    }

    /// `overflowing_mul_in_into` with the local buffer alone, kept in its own frame so wide
    /// callers do not reserve full-width scratch when `need <= LOCAL_LIMBS`.
    #[inline(never)]
    const fn overflowing_mul_local_into<const N: usize>(
      product: &mut [Limb; N],
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
      need: usize,
    ) -> bool {
      let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
      let (work, _) = local.split_at_mut(need);
      overflowing_mul_in_into(product, lhs, rhs, la, lb, work, THRESHOLDS)
    }

    /// `overflowing_mul_in_into` with `K` arrays of the storage as its working space, kept in its
    /// own frame so short operands taking the local buffer never allocate `[[Limb; N]; K]`.
    #[cfg(not(target_pointer_width = "16"))]
    #[inline(never)]
    const fn overflowing_mul_on_arrays_into<const N: usize, const K: usize>(
      product: &mut [Limb; N],
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
    ) -> bool {
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      overflowing_mul_in_into(product, lhs, rhs, la, lb, work.as_flattened_mut(), THRESHOLDS)
    }

    /// `overflowing_mul_in_into` with `K` arrays of the storage as its working space, or, in a
    /// storage whose arrays hold more than the local buffer, with that buffer for operands whose
    /// need it holds. `overflowing_mul_into` checks that `K` arrays hold every need of the width.
    #[cfg(not(target_pointer_width = "16"))]
    const fn overflowing_mul_on_into<const N: usize, const K: usize>(
      product: &mut [Limb; N],
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
    ) -> bool {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } {
        let need = overflowing_mul_need(la, lb, N, THRESHOLDS);
        if need <= LOCAL_LIMBS {
          return overflowing_mul_local_into(product, lhs, rhs, la, lb, need);
        }
      }
      overflowing_mul_on_arrays_into::<N, K>(product, lhs, rhs, la, lb)
    }

    /// `lhs * rhs` modulo `2^(B * N)` written into zeroed `product`, returning whether the
    /// product is `2^(B * N)` or more, without materializing `([Limb; N], bool)`.
    const fn overflowing_mul_into<const N: usize>(
      product: &mut [Limb; N],
      lhs: &[Limb; N],
      rhs: &[Limb; N],
    ) -> bool {
      let (la, lb) = (significant_limbs(lhs), significant_limbs(rhs));
      #[cfg(target_pointer_width = "16")]
      {
        if smaller(la, lb) < THRESHOLDS.karatsuba {
          return overflowing_mul_rows_into(product, lhs, rhs, la, lb);
        }
        let need = overflowing_mul_need(la, lb, N, THRESHOLDS);
        if need <= LOCAL_LIMBS {
          return overflowing_mul_local_into(product, lhs, rhs, la, lb, need);
        }
        overflowing_mul_rows_into(product, lhs, rhs, la, lb)
      }
      #[cfg(not(target_pointer_width = "16"))]
      {
        // The one check of the working space, as in `widening_mul`. The `4` of the call is
        // `overflowing_mul_arrays(N)`.
        const {
          assert!(
            overflowing_mul_bound(N, THRESHOLDS) <= overflowing_mul_arrays(N).saturating_mul(N)
          )
        };
        if const { overflowing_mul_arrays(N) == 0 } || smaller(la, lb) < THRESHOLDS.karatsuba {
          return overflowing_mul_rows_into(product, lhs, rhs, la, lb);
        }
        if const { !arrays_fit_object(4, N) } {
          let need = overflowing_mul_need(la, lb, N, THRESHOLDS);
          if need <= LOCAL_LIMBS {
            return overflowing_mul_local_into(product, lhs, rhs, la, lb, need);
          }
          return overflowing_mul_rows_into(product, lhs, rhs, la, lb);
        }
        overflowing_mul_on_into::<N, 4>(product, lhs, rhs, la, lb)
      }
    }

    /// `lhs * rhs` modulo `2^(B * N)`, and whether the product is `2^(B * N)` or more. Operands
    /// whose shorter one has fewer significant limbs than the Karatsuba threshold multiply by
    /// rows; the others by the kernels of `multiply`, or by Mulders' low product where the product
    /// passes the top limb by two limbs or more, in working space that this function declares: four
    /// arrays of the storage, or a local buffer for short operands of a wide storage.
    pub(crate) const fn overflowing_mul<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
    ) -> ([Limb; N], bool) {
      let mut product = [0; N];
      let overflow = overflowing_mul_into(&mut product, lhs, rhs);
      (product, overflow)
    }

    /// `lhs * rhs` modulo `2^(B * N)`. Requires the product to be representable.
    pub(crate) const fn mul<const N: usize>(lhs: &[Limb; N], rhs: &[Limb; N]) -> [Limb; N] {
      let mut product = [0; N];
      let overflow = overflowing_mul_into(&mut product, lhs, rhs);
      debug_assert!(!overflow, "multiplication overflowed");
      product
    }

    /// The arrays of the storage that `widening_mul` declares as its working space for a storage of
    /// `n` limbs: none below the Karatsuba threshold, where every product takes rows, and three
    /// from it, which hold `product_bound`.
    #[cfg(any(test, not(target_pointer_width = "16")))]
    const fn widening_mul_arrays(n: usize) -> usize {
      if n < THRESHOLDS.karatsuba { 0 } else { 3 }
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

    /// `lhs * rhs` as `2 * N` limbs, computing both the `la + lb`-limb product and its scratch
    /// inside the local buffer and copying the result into separate `[Limb; N]` halves so no
    /// multi-array object is declared. Requires `la >= 1`, `lb >= 1`, and
    /// `la + lb + need <= LOCAL_LIMBS` with `need >= multiply_need(la, lb, THRESHOLDS)`.
    #[inline(never)]
    const fn widening_mul_local<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
      need: usize,
    ) -> ([Limb; N], [Limb; N]) {
      let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
      let (prod, rest) = local.split_at_mut(la + lb);
      let (scratch, _) = rest.split_at_mut(need);
      multiply(prod, lhs.split_at(la).0, rhs.split_at(lb).0, scratch, THRESHOLDS);
      let mut low = [0; N];
      let mut high = [0; N];
      let low_len = smaller(la + lb, N);
      let mut i = 0;
      while i < low_len {
        low[i] = prod[i];
        i += 1;
      }
      let mut j = low_len;
      while j < la + lb {
        high[j - N] = prod[j];
        j += 1;
      }
      (low, high)
    }

    /// `lhs * rhs` as `2 * N` limbs, computed in the pair that it returns, with the scratch of
    /// `multiply` in `work`, which holds at least `multiply_need(la, lb, t)` limbs and is written
    /// before it is read. Requires `la` and `lb`, the significant limbs, to be one or more.
    #[cfg(any(test, not(target_pointer_width = "16")))]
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

    /// `widening_mul_in` with the local buffer alone, kept in its own frame so short operands do
    /// not reserve `[[Limb; N]; K]`.
    #[cfg(not(target_pointer_width = "16"))]
    #[inline(never)]
    const fn widening_mul_on_local<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
      need: usize,
    ) -> ([Limb; N], [Limb; N]) {
      let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
      let (work, _) = local.split_at_mut(need);
      widening_mul_in(lhs, rhs, la, lb, work, THRESHOLDS)
    }

    /// `widening_mul_in` with `K` arrays of the storage as its working space, kept in its own
    /// frame so short operands taking the local buffer never allocate `[[Limb; N]; K]`.
    #[cfg(not(target_pointer_width = "16"))]
    #[inline(never)]
    const fn widening_mul_on_arrays<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
    ) -> ([Limb; N], [Limb; N]) {
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      widening_mul_in(lhs, rhs, la, lb, work.as_flattened_mut(), THRESHOLDS)
    }

    /// `widening_mul_in` with `K` arrays of the storage as its working space, or, in a storage
    /// whose arrays hold more than the local buffer, with that buffer for operands whose need it
    /// holds. `widening_mul` checks that `K` arrays hold every need of the width.
    #[cfg(not(target_pointer_width = "16"))]
    const fn widening_mul_on<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      la: usize,
      lb: usize,
    ) -> ([Limb; N], [Limb; N]) {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } {
        let need = multiply_need(la, lb, THRESHOLDS);
        if need <= LOCAL_LIMBS {
          return widening_mul_on_local(lhs, rhs, la, lb, need);
        }
      }
      widening_mul_on_arrays::<N, K>(lhs, rhs, la, lb)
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
      #[cfg(target_pointer_width = "16")]
      {
        if smaller(la, lb) < THRESHOLDS.karatsuba {
          return widening_mul_rows(lhs, rhs, la, lb);
        }
        let need = multiply_need(la, lb, THRESHOLDS);
        if la.saturating_add(lb).saturating_add(need) <= LOCAL_LIMBS {
          return widening_mul_local(lhs, rhs, la, lb, need);
        }
        widening_mul_rows(lhs, rhs, la, lb)
      }
      #[cfg(not(target_pointer_width = "16"))]
      {
        // The arrays hold what any two values of this width need. The check is made once, here,
        // where the count of the arrays is chosen, and for every width that a build names: the
        // function that is given the arrays checks nothing, since the compiler may evaluate its
        // constants for a count that this width never takes. The `3` of the call is
        // `widening_mul_arrays(N)`, which stable Rust cannot pass as a constant argument computed
        // from a generic `N`.
        const {
          assert!(product_bound(N, THRESHOLDS) <= widening_mul_arrays(N).saturating_mul(N))
        };
        if const { widening_mul_arrays(N) == 0 } || smaller(la, lb) < THRESHOLDS.karatsuba {
          return widening_mul_rows(lhs, rhs, la, lb);
        }
        if const { !arrays_fit_object(3, N) } {
          let need = multiply_need(la, lb, THRESHOLDS);
          if la.saturating_add(lb).saturating_add(need) <= LOCAL_LIMBS {
            return widening_mul_local(lhs, rhs, la, lb, need);
          }
          return widening_mul_rows(lhs, rhs, la, lb);
        }
        widening_mul_on::<N, 3>(lhs, rhs, la, lb)
      }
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
      larger(
        larger(high, n.saturating_add(multiply_need(hi, lo, t))),
        low,
      )
    }

    /// At least the scratch limbs that `divide_block` touches for `m` quotient limbs and `dn`
    /// divisor limbs.
    const fn divide_block_need(m: usize, dn: usize, t: Thresholds) -> usize {
      if m < t.division_halves {
        0
      } else if m < dn {
        larger(
          divide_halves_need(m, t),
          dn.saturating_add(multiply_need(m, dn - m, t)),
        )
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

    /// The limbs of the local buffer, a kibibyte, in which `div_rem` divides short operands of a
    /// storage whose arrays hold more: a short division in a wide storage then clears the buffer,
    /// and not the arrays.
    const LOCAL_LIMBS: usize = 1024 / LIMB_BYTES;

    /// The limbs of working space that `div_rem_in` uses for a dividend of `ln` significant limbs
    /// and a divisor of `dn`: the dividend with the limb above it, the divisor, and, for a long
    /// divisor and a long quotient, the scratch of the division by halves, for a normalized
    /// dividend of `ln` or `ln + 1` limbs, which the shift decides.
    const fn div_rem_need(ln: usize, dn: usize, t: Thresholds) -> usize {
      let halves = if dn >= t.division_halves && ln >= dn.saturating_add(t.division_halves) {
        larger(divide_by_halves_need(ln, dn, t), divide_by_halves_need(ln + 1, dn, t))
      } else {
        0
      };
      ln.saturating_add(1)
        .saturating_add(dn)
        .saturating_add(halves)
    }

    /// The arrays of the storage that `div_rem` declares as its working space for a storage of `n`
    /// limbs: three hold the limbs of `div_rem_bound` below the storages where the division by
    /// halves runs, and stable Rust names no array of `2 * n + 1` limbs for a generic `n`; four
    /// from there.
    #[cfg(any(test, not(target_pointer_width = "16")))]
    const fn div_rem_arrays(n: usize) -> usize {
      if n < 2 * THRESHOLDS.division_halves { 3 } else { 4 }
    }

    /// At least the limbs that `div_rem_in` uses for any two values of a storage of `n` limbs:
    /// none where no divisor has two limbs; a dividend and a divisor that fill the storage, below
    /// the storages where the division by halves runs; and four times `n` from there, which holds
    /// the halves' scratch too, at most 2.8 times the divisor. A closed form; it saturates.
    #[cfg(any(test, not(target_pointer_width = "16")))]
    const fn div_rem_bound(n: usize, t: Thresholds) -> usize {
      if n < 2 {
        0
      } else if n < 2 * t.division_halves {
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
      if dn >= t.division_halves && ln >= dn.saturating_add(t.division_halves) {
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

    /// `div_rem` without any multi-array scratch object: holds the shifted dividend and divisor
    /// in separate `[Limb; N]` arrays (handling a carry past limb `N - 1` when `ln == N` with one
    /// top schoolbook step before `divide_schoolbook`), so it compiles on 16-bit targets for every
    /// representable `[Limb; N]`. Requires `dn >= 2` and `ln >= dn`.
    #[inline(never)]
    const fn div_rem_single_arrays<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      ln: usize,
      dn: usize,
    ) -> ([Limb; N], [Limb; N]) {
      let mut np = [0; N];
      let mut dp = [0; N];
      let shift = rhs[dn - 1].leading_zeros();
      let lost = shift_left_into(&mut dp, rhs, dn, shift);
      debug_assert!(lost == 0, "normalization dropped divisor bits");
      let top = shift_left_into(&mut np, lhs, ln, shift);
      let dp_slice = dp.split_at(dn).0;
      let v = reciprocal_pair(dp_slice[dn - 1], dp_slice[dn - 2]);
      let mut quotient = [0; N];
      if top != 0 && ln == N {
        // `top < 2^shift <= 2^(B - 1) <= dp[dn - 1]`, so the top `dn` limbs are below `dp` and the
        // first quotient limb at `j = N - dn` uses `(top, np[N - 1], np[N - 2])`.
        let j = N - dn;
        let (d1, d0) = (dp_slice[dn - 1], dp_slice[dn - 2]);
        let (estimate, r1, r0) = quotient_limb(top, np[N - 1], np[N - 2], d1, d0, v);
        let borrow = submul_limb(&mut np, j, dp_slice, dn - 2, estimate);
        let (r0, low_borrow) = r0.overflowing_sub(borrow);
        let (r1, high_borrow) = r1.overflowing_sub(low_borrow as Limb);
        np[N - 2] = r0;
        np[N - 1] = r1;
        quotient[j] = if high_borrow {
          let carry = add_back(&mut np, j, dp_slice);
          debug_assert!(carry, "the add-back cancels the borrow");
          estimate - 1
        } else {
          estimate
        };
        let high = divide_schoolbook(&mut np, dp_slice, v);
        debug_assert!(high == 0, "remainder of top step must be below divisor");
        let mut k = 0;
        while k < j {
          quotient[k] = np[dn + k];
          k += 1;
        }
      } else {
        let nn = if top != 0 {
          np[ln] = top;
          ln + 1
        } else {
          ln
        };
        let qn = nn - dn;
        let high = divide_schoolbook(np.split_at_mut(nn).0, dp_slice, v);
        let mut k = 0;
        while k < qn {
          quotient[k] = np[dn + k];
          k += 1;
        }
        quotient[qn] = high;
      }
      (quotient, shift_right_from::<N>(&np, dn, shift))
    }

    /// `div_rem_in` with the local buffer alone, kept in its own frame so short divisions do not
    /// reserve full-width scratch.
    #[inline(never)]
    const fn div_rem_local<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      ln: usize,
      dn: usize,
      need: usize,
      t: Thresholds,
    ) -> ([Limb; N], [Limb; N]) {
      let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
      let (work, _) = local.split_at_mut(need);
      div_rem_in(lhs, rhs, ln, dn, work, t)
    }

    /// `div_rem_in` with `K` arrays of the storage as its working space, kept in its own frame so
    /// short divisions taking the local buffer never allocate `[[Limb; N]; K]`.
    #[cfg(not(target_pointer_width = "16"))]
    #[inline(never)]
    const fn div_rem_on_arrays<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      ln: usize,
      dn: usize,
    ) -> ([Limb; N], [Limb; N]) {
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      div_rem_in(lhs, rhs, ln, dn, work.as_flattened_mut(), THRESHOLDS)
    }

    /// `div_rem_in` with `K` arrays of the storage as its working space, or, in a storage whose
    /// arrays hold more than the local buffer, with that buffer for operands whose need it holds.
    /// `div_rem` checks that `K` arrays hold every need of the width.
    #[cfg(not(target_pointer_width = "16"))]
    const fn div_rem_on<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      ln: usize,
      dn: usize,
    ) -> ([Limb; N], [Limb; N]) {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } {
        let need = div_rem_need(ln, dn, THRESHOLDS);
        if need <= LOCAL_LIMBS {
          return div_rem_local(lhs, rhs, ln, dn, need, THRESHOLDS);
        }
      }
      div_rem_on_arrays::<N, K>(lhs, rhs, ln, dn)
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
      #[cfg(target_pointer_width = "16")]
      {
        let need = div_rem_need(ln, dn, THRESHOLDS);
        if need <= LOCAL_LIMBS {
          return div_rem_local(lhs, rhs, ln, dn, need, THRESHOLDS);
        }
        let plain_need = div_rem_need(ln, dn, PLAIN);
        if plain_need <= LOCAL_LIMBS {
          return div_rem_local(lhs, rhs, ln, dn, plain_need, PLAIN);
        }
        div_rem_single_arrays(lhs, rhs, ln, dn)
      }
      #[cfg(not(target_pointer_width = "16"))]
      {
        // The arrays hold what any two values of this width need. The check is made once, here,
        // where the count of the arrays is chosen, and for every width that a build names: the
        // function that is given the arrays checks nothing, since the compiler may evaluate its
        // constants for a count that this width never takes. The `4` and the `3` of the calls are
        // `div_rem_arrays(N)`, which stable Rust cannot pass as a constant argument computed from
        // a generic `N`.
        const {
          assert!(div_rem_bound(N, THRESHOLDS) <= div_rem_arrays(N).saturating_mul(N))
        };
        if const { !arrays_fit_object(div_rem_arrays(N), N) } {
          let need = div_rem_need(ln, dn, THRESHOLDS);
          if need <= LOCAL_LIMBS {
            return div_rem_local(lhs, rhs, ln, dn, need, THRESHOLDS);
          }
          let plain_need = div_rem_need(ln, dn, PLAIN);
          if plain_need <= LOCAL_LIMBS {
            return div_rem_local(lhs, rhs, ln, dn, plain_need, PLAIN);
          }
          return div_rem_single_arrays(lhs, rhs, ln, dn);
        }
        if const { div_rem_arrays(N) == 4 } {
          div_rem_on::<N, 4>(lhs, rhs, ln, dn)
        } else {
          div_rem_on::<N, 3>(lhs, rhs, ln, dn)
        }
      }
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

    /// Parses `digits`, the digits of `radix` without a sign, as a magnitude of at most
    /// `2^limit - 1`, or of at most `2^limit` if `power`, with the errors of the native
    /// `from_str_radix` from the left: a byte that is not a digit of `radix` is `InvalidDigit`,
    /// unless the digits before it already exceed the limit, which is `PosOverflow`, or
    /// `NegOverflow` if `negative`. No digits are zero. Requires `2 <= radix <= 36` and
    /// `limit <= B * N`, and `limit < B * N` if `power`.
    ///
    /// The digits are gathered in a `u64` and appended `chunk_digits(radix)` at a time, each chunk
    /// with one pass over the limbs. The value only grows with each digit, so the limit checked
    /// after each chunk and before a byte that is not a digit gives the error that a check after
    /// each digit gives.
    pub(crate) const fn parse_magnitude<const N: usize>(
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
        [b'+', digits @ ..] => parse_magnitude(digits, radix, bits, false, false),
        digits => parse_magnitude(digits, radix, bits, false, false),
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

    /// `lhs / rhs` rounded up, and `false`, or `None` if `rhs` is zero.
    pub(crate) const fn div_ceil_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> Option<([Limb; N], bool)> {
      match div_rem_bits(lhs, rhs, bits) {
        // A nonzero remainder needs `rhs >= 2`, so the quotient is at most half of `lhs` and one
        // more does not overflow.
        Some((quotient, remainder, _)) if !is_zero(&remainder) => {
          Some((overflowing_add(&quotient, &one()).0, false))
        }
        Some((quotient, _, overflow)) => Some((quotient, overflow)),
        None => None,
      }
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
      if is_zero(&remainder) {
        return Some((*lhs, false));
      }
      // `rhs - remainder` is below `rhs`, so it does not borrow and has `bits` bits.
      Some(overflowing_add_bits(
        lhs,
        &overflowing_sub(rhs, &remainder).0,
        bits,
      ))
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
      if n < t.hensel_halves || m < t.hensel_halves || m <= 1 {
        exact_divide_schoolbook(np, dp, inverse);
        return;
      }
      // Process long quotients in divisor-sized blocks so each subproblem stays balanced.
      if n >= m.saturating_mul(2) {
        let mut off = 0;
        while n - off >= m.saturating_mul(2) {
          let (block, rest_np) = part_mut(np, off, n - off).split_at_mut(m);
          exact_divide_halves(block, dp, inverse, scratch, t);
          let (prod, rest_scratch) = scratch.split_at_mut(2 * m);
          multiply(prod, block, dp, rest_scratch, t);
          sub_assign(rest_np, part(prod, m, m));
          off += m;
        }
        let tail = part_mut(np, off, n - off);
        exact_divide_halves(tail, dp, inverse, scratch, t);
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
      if n < t.hensel_halves || m < t.hensel_halves || m <= 1 {
        return 0;
      }
      if n >= m.saturating_mul(2) {
        let tail = m + (n % m);
        return larger(
          larger(
            exact_divide_need(m, m, t),
            m.saturating_mul(2)
              .saturating_add(multiply_need(m, m, t)),
          ),
          exact_divide_need(tail, m, t),
        );
      }
      let h = n - n / 2;
      let len0 = smaller(m, h);
      let mn = smaller(m, n);
      let len1 = if mn > h { mn - h } else { 0 };
      let high_part = if len1 == n - h {
        (n - h).saturating_add(low_product_need(n - h, t))
      } else if len1 > 0 {
        (n - h)
          .saturating_add(len1)
          .saturating_add(multiply_need(n - h, len1, t))
      } else {
        0
      };
      larger(
        larger(
          exact_divide_need(h, len0, t),
          h.saturating_add(len0)
            .saturating_add(multiply_need(h, len0, t)),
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
      divisor.saturating_add(exact_divide_need(qn, dl, t))
    }

    /// At least the limbs that `exact_quotient_in` uses for any two values of a storage of `n`
    /// limbs: the shifted divisor, at most half the storage, below the threshold of the division
    /// by halves, and twice the storage from it. A closed form; it saturates.
    #[cfg(any(test, not(target_pointer_width = "16")))]
    const fn exact_quotient_bound(n: usize, t: Thresholds) -> usize {
      if n < t.hensel_halves {
        n.div_ceil(2)
      } else {
        n.saturating_mul(2)
      }
    }

    /// The arrays of the storage that `exact_quotient` declares: one, and two from the threshold of
    /// the division by halves, which hold `exact_quotient_bound`.
    #[cfg(any(test, not(target_pointer_width = "16")))]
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
        // A divisor of one limb is a scalar, which takes no scratch and divides in place.
        let mut divisor: [Limb; 1] = [0];
        shift_right_into(&mut divisor, rhs, at, bits);
        if divisor[0] != 1 {
          let inverse = inverse_of_odd_limb(divisor[0]);
          exact_divide_schoolbook(quotient.split_at_mut(qn).0, &divisor, inverse);
        }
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

    /// `exact_quotient_in` with the local buffer alone, kept in its own frame so short quotients
    /// do not reserve full-width scratch.
    #[inline(never)]
    const fn exact_quotient_local<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      shift: u32,
      qn: usize,
      dl: usize,
      need: usize,
      t: Thresholds,
    ) -> [Limb; N] {
      let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
      let (work, _) = local.split_at_mut(need);
      exact_quotient_in(lhs, rhs, shift, qn, dl, work, t)
    }

    /// `exact_quotient_in` with one storage array for a bit-shifted divisor under `PLAIN`
    /// thresholds, kept in its own frame so zero-scratch and local-buffer callers never reserve
    /// `[Limb; N]`.
    #[inline(never)]
    const fn exact_quotient_plain_array<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      shift: u32,
      qn: usize,
      dl: usize,
    ) -> [Limb; N] {
      let mut work: [Limb; N] = [0; N];
      exact_quotient_in(lhs, rhs, shift, qn, dl, &mut work, PLAIN)
    }

    /// `exact_quotient_in` with `K` arrays of the storage as its working space, kept in its own
    /// frame so short quotients taking the local buffer never allocate `[[Limb; N]; K]`.
    #[cfg(not(target_pointer_width = "16"))]
    #[inline(never)]
    const fn exact_quotient_on_arrays<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      shift: u32,
      qn: usize,
      dl: usize,
    ) -> [Limb; N] {
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      exact_quotient_in(lhs, rhs, shift, qn, dl, work.as_flattened_mut(), THRESHOLDS)
    }

    /// `exact_quotient_in` with `K` arrays of the storage as its working space, or, in a storage
    /// whose arrays hold more than the local buffer, with that buffer when `need` fits.
    /// `exact_quotient` checks that `K` arrays hold every need of the width.
    #[cfg(not(target_pointer_width = "16"))]
    const fn exact_quotient_on<const N: usize, const K: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      shift: u32,
      qn: usize,
      dl: usize,
      need: usize,
    ) -> [Limb; N] {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } && need <= LOCAL_LIMBS {
        return exact_quotient_local(lhs, rhs, shift, qn, dl, need, THRESHOLDS);
      }
      exact_quotient_on_arrays::<N, K>(lhs, rhs, shift, qn, dl)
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
      let bit_shift = shift % Limb::BITS != 0;
      let need = exact_quotient_need(qn, dl, bit_shift, THRESHOLDS);
      // A quotient below the threshold of the division by halves takes no working space when its
      // divisor is read where it is: shifted by whole limbs, or of one limb.
      if need == 0 {
        let mut none: [Limb; 0] = [];
        return exact_quotient_in(lhs, rhs, shift, qn, dl, &mut none, THRESHOLDS);
      }
      #[cfg(target_pointer_width = "16")]
      {
        if need <= LOCAL_LIMBS {
          return exact_quotient_local(lhs, rhs, shift, qn, dl, need, THRESHOLDS);
        }
        if !bit_shift || dl == 1 {
          let mut none: [Limb; 0] = [];
          return exact_quotient_in(lhs, rhs, shift, qn, dl, &mut none, PLAIN);
        }
        if dl <= LOCAL_LIMBS {
          return exact_quotient_local(lhs, rhs, shift, qn, dl, dl, PLAIN);
        }
        exact_quotient_plain_array(lhs, rhs, shift, qn, dl)
      }
      #[cfg(not(target_pointer_width = "16"))]
      {
        // The one check of the working space, as in `div_rem`. The `2` and the `1` of the calls
        // are `exact_quotient_arrays(N)`.
        const {
          assert!(exact_quotient_bound(N, THRESHOLDS) <= exact_quotient_arrays(N).saturating_mul(N))
        };
        if const { !arrays_fit_object(exact_quotient_arrays(N), N) } {
          if need <= LOCAL_LIMBS {
            return exact_quotient_local(lhs, rhs, shift, qn, dl, need, THRESHOLDS);
          }
          if !bit_shift || dl == 1 {
            let mut none: [Limb; 0] = [];
            return exact_quotient_in(lhs, rhs, shift, qn, dl, &mut none, PLAIN);
          }
          if dl <= LOCAL_LIMBS {
            return exact_quotient_local(lhs, rhs, shift, qn, dl, dl, PLAIN);
          }
          return exact_quotient_plain_array(lhs, rhs, shift, qn, dl);
        }
        if const { exact_quotient_arrays(N) == 2 } {
          exact_quotient_on::<N, 2>(lhs, rhs, shift, qn, dl, need)
        } else {
          exact_quotient_on::<N, 1>(lhs, rhs, shift, qn, dl, need)
        }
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

    /// The significant bit length of `value` with `length` significant limbs.
    const fn significant_bits<const N: usize>(value: &[Limb; N], length: usize) -> u64 {
      if length == 0 {
        0
      } else {
        (length as u64) * (Limb::BITS as u64) - (value[length - 1].leading_zeros() as u64)
      }
    }

    /// The limbs needed to hold `bits` bits, capped at `n`.
    const fn limbs_of_bits(bits: u64, n: usize) -> usize {
      if bits == u64::MAX {
        return n;
      }
      let limbs = bits.div_ceil(Limb::BITS as u64);
      if limbs >= n as u64 { n } else { limbs as usize }
    }

    /// Region lengths `(bases_len, powers_len, prod_len, scratch_len)` that `overflowing_pow_in`
    /// needs for a base of `bits` significant bits to the power `exp` in a storage of `n` limbs:
    /// `exp == 2` squares `base` directly into `2 * length` limbs plus `square_need(length, t)`,
    /// and higher exponents trace the bit bounds across the `<= 32` loop steps so small-operand
    /// steps request no recursive scratch.
    const fn pow_layout(bits: u64, exp: u32, n: usize, t: Thresholds) -> (usize, usize, usize, usize) {
      if exp < 2 || bits == 0 || n == 0 {
        return (0, 0, 0, 0);
      }
      if exp == 2 {
        let len = limbs_of_bits(bits, n);
        return (0, 0, len.saturating_mul(2), square_need(len, t));
      }
      let mut b_bits = bits;
      let mut p_bits: u64 = 0;
      let mut has_power = false;
      let mut e = exp;
      let mut bases_len = limbs_of_bits(b_bits, n);
      let mut powers_len: usize = 0;
      let mut prod_len: usize = 0;
      let mut scratch_len: usize = 0;
      loop {
        let lb = limbs_of_bits(b_bits, n);
        if e & 1 == 1 {
          if !has_power {
            if e == 1 {
              break;
            }
            p_bits = b_bits;
            powers_len = larger(powers_len, lb);
            has_power = true;
          } else {
            let lp = limbs_of_bits(p_bits, n);
            prod_len = larger(prod_len, lp.saturating_add(lb));
            if smaller(lp, lb) >= t.karatsuba {
              scratch_len = larger(scratch_len, product_bound(larger(lp, lb), t));
            }
            if e == 1 {
              break;
            }
            p_bits = p_bits.saturating_add(b_bits);
            powers_len = larger(powers_len, limbs_of_bits(p_bits, n));
          }
        }
        e >>= 1;
        prod_len = larger(prod_len, lb.saturating_mul(2));
        if lb >= t.square_karatsuba {
          scratch_len = larger(scratch_len, product_bound(lb, t));
        }
        b_bits = b_bits.saturating_mul(2);
        bases_len = larger(bases_len, limbs_of_bits(b_bits, n));
      }
      (bases_len, powers_len, prod_len, scratch_len)
    }

    /// At least the limbs of working space that `overflowing_pow_in` uses for a base of `bits`
    /// significant bits to the power `exp` in a storage of `n` limbs, bounded by
    /// `overflowing_pow_bound(n, t)`.
    const fn overflowing_pow_need(bits: u64, exp: u32, n: usize, t: Thresholds) -> usize {
      let (bases_len, powers_len, prod_len, scratch_len) = pow_layout(bits, exp, n, t);
      bases_len
        .saturating_add(powers_len)
        .saturating_add(prod_len)
        .saturating_add(scratch_len)
    }

    /// At least the limbs that `overflowing_pow_in` uses for any base and exponent in a storage of
    /// `n` limbs: its need at `l = n`, four arrays below the threshold of the products' scratch,
    /// and seven from it.
    #[cfg(any(test, not(target_pointer_width = "16")))]
    const fn overflowing_pow_bound(n: usize, t: Thresholds) -> usize {
      n.saturating_mul(4).saturating_add(product_bound(n, t))
    }

    /// The arrays of the storage that `overflowing_pow` declares as its working space for a
    /// storage of `n` limbs: the base, the power and a product of two arrays, and from the
    /// threshold of the products' scratch three more.
    #[cfg(any(test, not(target_pointer_width = "16")))]
    const fn overflowing_pow_arrays(n: usize) -> usize {
      if n < smaller(THRESHOLDS.karatsuba, THRESHOLDS.square_karatsuba) {
        4
      } else {
        7
      }
    }

    /// `base^exp` modulo `2^(B * N)`, and whether it is `2^(B * N)` or more, computed in `work`,
    /// which holds at least `overflowing_pow_need(bits, exp, N, t)` limbs. Requires `exp >= 2`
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
      let bits = significant_bits(base, length);
      debug_assert!(
        work.len() >= overflowing_pow_need(bits, exp, N, t),
        "the working space is short"
      );
      if exp == 2 {
        let (product, scratch) = work.split_at_mut(2 * length);
        square(product, base.split_at(length).0, scratch, t);
        let mut power = [0; N];
        let keep = smaller(2 * length, N);
        let mut i = 0;
        while i < keep {
          power[i] = product[i];
          i += 1;
        }
        let mut overflow = false;
        let mut j = N;
        while j < 2 * length {
          overflow |= product[j] != 0;
          j += 1;
        }
        return (power, overflow);
      }
      let (bases_len, powers_len, prod_len, _) = pow_layout(bits, exp, N, t);
      let (bases, rest) = work.split_at_mut(bases_len);
      let (powers, rest) = rest.split_at_mut(powers_len);
      let (product, scratch) = rest.split_at_mut(prod_len);
      let mut i = 0;
      while i < length {
        bases[i] = base[i];
        i += 1;
      }
      let (mut lb, mut lp) = (length, 0);
      let mut has_power = false;
      let mut overflow = false;
      loop {
        if exp & 1 == 1 {
          if !has_power {
            if exp == 1 {
              let mut power = [0; N];
              i = 0;
              while i < lb {
                power[i] = bases[i];
                i += 1;
              }
              return (power, overflow);
            }
            i = 0;
            while i < lb {
              powers[i] = bases[i];
              i += 1;
            }
            lp = lb;
            has_power = true;
          } else {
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
            if exp == 1 {
              let mut power = [0; N];
              let keep = smaller(lp + lb, N);
              i = 0;
              while i < keep {
                power[i] = product[i];
                i += 1;
              }
              let mut j = N;
              while j < lp + lb {
                overflow |= product[j] != 0;
                j += 1;
              }
              return (power, overflow);
            }
            let (kept, carried) = keep_low::<N>(product.split_at(lp + lb).0, powers);
            lp = kept;
            overflow |= carried;
            // A nonzero power reaches zero only past `2^(B * N)`, and every later product keeps it
            // there.
            if lp == 0 {
              debug_assert!(overflow, "the power wrapped to zero");
              return ([0; N], true);
            }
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

    /// `base^exp` modulo `2^(B * N)`, and whether it is `2^(B * N)` or more, using only single
    /// storage arrays and row products so it never declares a multi-array scratch object. Requires
    /// `N >= 2`, `exp >= 2`, and `base > 1`.
    #[inline(never)]
    const fn overflowing_pow_rows<const N: usize>(
      base: &[Limb; N],
      mut exp: u32,
    ) -> ([Limb; N], bool) {
      let mut base = *base;
      let mut power = one::<N>();
      let mut lb = significant_limbs(&base);
      let mut lp = 1;
      let mut overflow = false;
      loop {
        if exp & 1 == 1 {
          let mut product = [0; N];
          let carried = overflowing_mul_rows_into(&mut product, &power, &base, lp, lb);
          power = product;
          overflow |= carried;
          lp = significant_limbs(&power);
          if lp == 0 {
            debug_assert!(overflow, "the power wrapped to zero");
            return ([0; N], true);
          }
          if exp == 1 {
            return (power, overflow);
          }
        }
        exp >>= 1;
        let mut squared = [0; N];
        let carried = overflowing_mul_rows_into(&mut squared, &base, &base, lb, lb);
        base = squared;
        overflow |= carried;
        lb = significant_limbs(&base);
        if lb == 0 {
          debug_assert!(overflow, "the base wrapped to zero");
          return ([0; N], true);
        }
      }
    }

    /// `overflowing_pow_in` with the local buffer alone, kept in its own frame so short powers do
    /// not reserve full-width scratch.
    #[inline(never)]
    const fn overflowing_pow_local<const N: usize>(
      base: &[Limb; N],
      length: usize,
      exp: u32,
      need: usize,
      t: Thresholds,
    ) -> ([Limb; N], bool) {
      let mut local: [Limb; LOCAL_LIMBS] = [0; LOCAL_LIMBS];
      let (work, _) = local.split_at_mut(need);
      overflowing_pow_in(base, length, exp, work, t)
    }

    /// `overflowing_pow_in` with `K` arrays of the storage as its working space, kept in its own
    /// frame so short powers taking the local buffer never allocate `[[Limb; N]; K]`.
    #[cfg(not(target_pointer_width = "16"))]
    #[inline(never)]
    const fn overflowing_pow_on_arrays<const N: usize, const K: usize>(
      base: &[Limb; N],
      length: usize,
      exp: u32,
    ) -> ([Limb; N], bool) {
      let mut work: [[Limb; N]; K] = [[0; N]; K];
      overflowing_pow_in(base, length, exp, work.as_flattened_mut(), THRESHOLDS)
    }

    /// `overflowing_pow_in` with `K` arrays of the storage as its working space, or, in a storage
    /// whose arrays hold more than the local buffer, with that buffer for a base and an exponent
    /// whose need it holds. `overflowing_pow` checks that `K` arrays hold every need of the width.
    #[cfg(not(target_pointer_width = "16"))]
    const fn overflowing_pow_on<const N: usize, const K: usize>(
      base: &[Limb; N],
      length: usize,
      exp: u32,
    ) -> ([Limb; N], bool) {
      if const { K.saturating_mul(N) > LOCAL_LIMBS } {
        let need = overflowing_pow_need(significant_bits(base, length), exp, N, THRESHOLDS);
        if need <= LOCAL_LIMBS {
          return overflowing_pow_local(base, length, exp, need, THRESHOLDS);
        }
      }
      overflowing_pow_on_arrays::<N, K>(base, length, exp)
    }

    /// `base^exp` modulo `2^(B * N)`, and whether it is `2^(B * N)` or more. Requires `N >= 1`.
    ///
    /// One limb is the limb's own power, and a power of zero or one, or to the exponent one, is
    /// the base itself. Every other power squares and multiplies in working space that this
    /// function declares: four arrays of the storage, or seven from the threshold of the products'
    /// scratch, or a local buffer for a short base and exponent of a wide storage.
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
      #[cfg(target_pointer_width = "16")]
      {
        let bits = significant_bits(base, length);
        let need = overflowing_pow_need(bits, exp, N, THRESHOLDS);
        if need <= LOCAL_LIMBS {
          return overflowing_pow_local(base, length, exp, need, THRESHOLDS);
        }
        let plain_need = overflowing_pow_need(bits, exp, N, PLAIN);
        if plain_need <= LOCAL_LIMBS {
          return overflowing_pow_local(base, length, exp, plain_need, PLAIN);
        }
        overflowing_pow_rows(base, exp)
      }
      #[cfg(not(target_pointer_width = "16"))]
      {
        // The one check of the working space, as in `widening_mul`. The `7` and the `4` of the
        // calls are `overflowing_pow_arrays(N)`.
        const {
          assert!(
            overflowing_pow_bound(N, THRESHOLDS) <= overflowing_pow_arrays(N).saturating_mul(N)
          )
        };
        if const { !arrays_fit_object(overflowing_pow_arrays(N), N) } {
          let bits = significant_bits(base, length);
          let need = overflowing_pow_need(bits, exp, N, THRESHOLDS);
          if need <= LOCAL_LIMBS {
            return overflowing_pow_local(base, length, exp, need, THRESHOLDS);
          }
          let plain_need = overflowing_pow_need(bits, exp, N, PLAIN);
          if plain_need <= LOCAL_LIMBS {
            return overflowing_pow_local(base, length, exp, plain_need, PLAIN);
          }
          return overflowing_pow_rows(base, exp);
        }
        if const { overflowing_pow_arrays(N) == 7 } {
          overflowing_pow_on::<N, 7>(base, length, exp)
        } else {
          overflowing_pow_on::<N, 4>(base, length, exp)
        }
      }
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
    const fn wrapping_neg<const N: usize>(value: &[Limb; N]) -> [Limb; N] {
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
      match $unsigned::parse_magnitude(digits, radix, limit, power, negative) {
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

    /// `lhs * rhs` wrapped to `bits` bits, and whether the product is outside the range of `bits`
    /// bits. Requires `bits <= B * N` and both values within that range.
    pub(crate) const fn overflowing_mul_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> ([Limb; N], bool) {
      let negative = is_negative(lhs) != is_negative(rhs);
      let (magnitude, carried) = $unsigned::overflowing_mul(&unsigned_abs(lhs), &unsigned_abs(rhs));
      // The wrapped product is the magnitude modulo `2^(B * N)` with the sign of the product, and
      // it overflows `B * N` bits when the magnitude does not fit them with that sign.
      let raw = if negative {
        wrapping_neg(&magnitude)
      } else {
        magnitude
      };
      let overflow = carried || checked_from_magnitude(&magnitude, negative).is_none();
      let wrapped = sign_extend(&raw, bits);
      (wrapped, overflow || !$unsigned::eq(&wrapped, &raw))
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

    /// The Euclidean quotient and remainder of `lhs / rhs`, the remainder never negative, and
    /// whether the quotient is outside the range of `bits` bits, as [`div_rem_bits`] gives them.
    pub(crate) const fn div_rem_euclid_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> Option<([Limb; N], [Limb; N], bool)> {
      match div_rem_bits(lhs, rhs, bits) {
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

    /// `lhs / rhs` rounded down, and whether it is outside the range of `bits` bits, as it is only
    /// for `MIN / -1`; or `None` if `rhs` is zero. Requires `bits <= B * N` and both values within
    /// that range.
    pub(crate) const fn div_floor_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> Option<([Limb; N], bool)> {
      match div_rem_bits(lhs, rhs, bits) {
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

    /// `lhs / rhs` rounded up, and whether it is outside the range of `bits` bits, as it is only
    /// for `MIN / -1`; or `None` if `rhs` is zero. Requires `bits <= B * N` and both values within
    /// that range.
    pub(crate) const fn div_ceil_bits<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      bits: u32,
    ) -> Option<([Limb; N], bool)> {
      match div_rem_bits(lhs, rhs, bits) {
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
      // The remainder of the division rounded toward negative infinity, which has the sign of
      // `rhs`: a remainder of the other sign plus `rhs`, which then differ in sign.
      let differs = !$unsigned::is_zero(&remainder) && is_negative(&remainder) != is_negative(rhs);
      let rounded = if differs {
        $unsigned::overflowing_add(&remainder, rhs).0
      } else {
        remainder
      };
      if $unsigned::is_zero(&rounded) {
        return Some((*lhs, false));
      }
      // `rounded` has the sign of `rhs` and a smaller magnitude, so `rhs - rounded` is exact and
      // within the range of `bits` bits.
      Some(overflowing_add_bits(
        lhs,
        &$unsigned::overflowing_sub(rhs, &rounded).0,
        bits,
      ))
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
      let raw = if negative {
        wrapping_neg(&magnitude)
      } else {
        magnitude
      };
      let overflow = carried || checked_from_magnitude(&magnitude, negative).is_none();
      let wrapped = sign_extend(&raw, bits);
      (wrapped, overflow || !$unsigned::eq(&wrapped, &raw))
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
