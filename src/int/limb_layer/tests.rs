//! The unit tests that every instance of `limb_layer!` shares.
//!
//! `limb_layer_tests!` writes them once, in terms of the instance's `Limb` and its number of bits
//! `B`, into the `tests` module of each instance, so that every test keeps the path of its
//! instance. The inputs depend on the limb type only through `B`: the `N`, the seeds and the order
//! of the random draws are the same for every instance, except that a random limb of more than 64
//! bits takes two draws. Each instance adds the tests that compare it with native integers, whose
//! widths differ from one limb type to another.
//!
//! The instances for the limb types other than `u64` share those tests as well: `other_limb_tests!`
//! writes their helpers, and `native_oracle!` writes each test against a native integer.

/// Defines, in the `tests` module of an instance of `limb_layer!`, the tests that every instance
/// shares, their helpers, and the imports that they and the instance's own tests use:
/// `limb_layer_tests!(unsigned)` for a lower layer, and `limb_layer_tests!(signed unsigned: m)`
/// for an upper layer over the lower layer `m`.
macro_rules! limb_layer_tests {
  (unsigned) => {
    use core::cmp::Ordering;
    use std::{format, string::ToString, vec, vec::Vec};

    use num_bigint::BigInt;

    use super::*;
    use crate::bigint;

    /// The number of bits of a limb.
    const B: u32 = Limb::BITS;

    /// The limb with only its top bit set.
    const HIGH: Limb = 1 << (B - 1);

    /// The number of bits of the widest values that the tests of digits write: 4096, or under Miri,
    /// which divides many narrow limbs slowly, 512 for limbs narrower than 32 bits.
    const WIDEST: u32 = if B < 32 && cfg!(miri) { 512 } else { 4096 };

    /// `2^(B * k)`.
    fn boundary<const N: usize>(k: usize) -> [Limb; N] {
      let mut value = [0; N];
      value[k] = 1;
      value
    }

    /// `2^(B * k) - 1`: the `k` lowest limbs all ones.
    fn ones_below<const N: usize>(k: usize) -> [Limb; N] {
      let mut value = [0; N];
      value[..k].fill(Limb::MAX);
      value
    }

    fn carries_and_borrows<const N: usize>() {
      let one = boundary::<N>(0);
      for k in 1..N {
        // A carry and a borrow across the `k` lowest limbs.
        assert_eq!(
          checked_add(&ones_below::<N>(k), &one),
          Some(boundary::<N>(k))
        );
        assert_eq!(
          checked_sub(&boundary::<N>(k), &one),
          Some(ones_below::<N>(k))
        );
        // And across one limb, from limb `k - 1` into limb `k`.
        let mut low = [0; N];
        low[k - 1] = Limb::MAX;
        let mut high = [0; N];
        high[k - 1] = HIGH;
        let mut carried = [0; N];
        carried[k - 1] = HIGH - 1;
        carried[k] = 1;
        assert_eq!(checked_add(&low, &high), Some(carried));
        assert_eq!(checked_sub(&carried, &high), Some(low));
      }
      // Out of the top limb.
      assert_eq!(overflowing_add(&[Limb::MAX; N], &one), ([0; N], true));
      assert_eq!(checked_add(&[Limb::MAX; N], &one), None);
      assert_eq!(checked_add(&boundary::<N>(N - 1), &[Limb::MAX; N]), None);
      assert_eq!(overflowing_sub(&[0; N], &one), ([Limb::MAX; N], true));
      assert_eq!(checked_sub(&[0; N], &one), None);
      assert_eq!(
        checked_sub(&ones_below::<N>(N - 1), &boundary::<N>(N - 1)),
        None
      );
      assert_eq!(checked_sub(&[Limb::MAX; N], &[Limb::MAX; N]), Some([0; N]));
    }

    #[test]
    fn carries_and_borrows_cross_every_limb() {
      carries_and_borrows::<3>();
      carries_and_borrows::<4>();
      carries_and_borrows::<5>();
      carries_and_borrows::<6>();
      carries_and_borrows::<7>();
      carries_and_borrows::<8>();
    }

    fn numeric_order<const N: usize>() {
      // The array order compares limb 0 first and would put 1 above `2^B`.
      let one = boundary::<N>(0);
      let two_pow_b = boundary::<N>(1);
      assert!(one > two_pow_b);
      assert_eq!(cmp(&one, &two_pow_b), Ordering::Less);
      assert!(le(&one, &two_pow_b) && !le(&two_pow_b, &one));
      assert_eq!(
        cmp(&ones_below::<N>(N - 1), &boundary::<N>(N - 1)),
        Ordering::Less
      );
      assert_eq!(cmp(&[Limb::MAX; N], &[Limb::MAX; N]), Ordering::Equal);
    }

    #[test]
    fn comparison_is_numeric() {
      numeric_order::<3>();
      numeric_order::<4>();
      numeric_order::<5>();
      numeric_order::<6>();
      numeric_order::<7>();
      numeric_order::<8>();
    }

    fn maximal_products<const N: usize>() {
      let max = bigint::from_limbs(&[Limb::MAX; N], false);
      let root = max.sqrt();
      let operands = [
        BigInt::ZERO,
        BigInt::from(1u8),
        root.clone(),
        &root + 1u8,
        max.clone(),
        BigInt::from(Limb::MAX),
        bigint::from_limbs(&ones_below::<N>(N - 1), false),
        bigint::from_limbs(&boundary::<N>(N - 1), false),
      ];
      for a in &operands {
        for b in &operands {
          let product = a * b;
          let (Some(limbs_a), Some(limbs_b)) = (
            bigint::to_limbs_of::<Limb, N>(a, false),
            bigint::to_limbs_of(b, false),
          ) else {
            panic!("operands fit");
          };
          match bigint::to_limbs_of::<Limb, N>(&product, false) {
            Some(expected) => assert_eq!(mul(&limbs_a, &limbs_b), expected, "{a} * {b}"),
            // The maximal operands whose product fits are around the square root.
            None => assert!(a > &root || b > &root),
          }
        }
      }
      // The largest square is `root^2`.
      let square = bigint::to_limbs_of::<Limb, N>(&(&root * &root), false).expect("fits");
      let root_limbs = bigint::to_limbs_of::<Limb, N>(&root, false).expect("fits");
      assert_eq!(mul(&root_limbs, &root_limbs), square);
      assert!(bigint::to_limbs_of::<Limb, N>(&((&root + 1u8) * (&root + 1u8)), false).is_none());
    }

    #[test]
    fn multiplication_with_maximal_operands() {
      maximal_products::<3>();
      maximal_products::<4>();
      maximal_products::<5>();
      maximal_products::<6>();
      maximal_products::<7>();
      maximal_products::<8>();
    }

    /// Checks `overflowing_mul` at the full width of `N` limbs against `num-bigint`, with the
    /// operands of `maximal_products` and seeded random ones.
    fn overflowing_products<const N: usize>() {
      let max = bigint::from_limbs(&[Limb::MAX; N], false);
      let root = max.sqrt();
      let mut operands = vec![
        BigInt::ZERO,
        BigInt::from(1u8),
        root.clone(),
        &root + 1u8,
        max.clone(),
        BigInt::from(Limb::MAX),
        bigint::from_limbs(&ones_below::<N>(N - 1), false),
        bigint::from_limbs(&boundary::<N>(N - 1), false),
      ];
      let mut rng = Rng(0x6f7e_7f10 ^ N as u64);
      let count = if cfg!(miri) { 4 } else { 64 };
      operands.extend((0..count).map(|_| bigint::from_limbs(&rng.limbs::<N>(), false)));
      let modulus = &max + 1u8;
      for a in &operands {
        for b in &operands {
          let product = a * b;
          let (Some(limbs_a), Some(limbs_b)) = (
            bigint::to_limbs_of::<Limb, N>(a, false),
            bigint::to_limbs_of(b, false),
          ) else {
            panic!("operands fit");
          };
          let (wrapped, overflow) = overflowing_mul(&limbs_a, &limbs_b);
          assert_eq!(
            bigint::from_limbs(&wrapped, false),
            &product % &modulus,
            "{a} * {b}"
          );
          assert_eq!(overflow, product > max, "{a} * {b}");
        }
      }
    }

    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn overflowing_mul_matches_big_integers() {
      overflowing_products::<1>();
      overflowing_products::<2>();
      overflowing_products::<3>();
      overflowing_products::<4>();
      overflowing_products::<5>();
      overflowing_products::<6>();
      overflowing_products::<7>();
      overflowing_products::<8>();
    }

    /// `2^(B * i) * 2^(B * j)` carries out of no limb, so only the partial products past the top
    /// limb report its overflow: the product is `2^(B * (i + j))`, which overflows exactly when
    /// `i + j >= N`, and then wraps to zero.
    fn boundary_products<const N: usize>() {
      for i in 0..N {
        for j in 0..N {
          let expected = if i + j < N {
            (boundary::<N>(i + j), false)
          } else {
            ([0; N], true)
          };
          assert_eq!(
            overflowing_mul(&boundary::<N>(i), &boundary::<N>(j)),
            expected,
            "2^({B} * {i}) * 2^({B} * {j})"
          );
        }
      }
    }

    #[test]
    fn boundary_products_overflow_past_the_top_limb() {
      boundary_products::<1>();
      boundary_products::<2>();
      boundary_products::<3>();
      boundary_products::<4>();
      boundary_products::<5>();
      boundary_products::<6>();
      boundary_products::<7>();
      boundary_products::<8>();
      // No limbs hold only zero, whose square does not overflow.
      assert_eq!(overflowing_mul::<0>(&[], &[]), ([], false));
    }

    /// Checks `widening_mul` at the full width of `N` limbs against `num-bigint`, with the operands
    /// of `overflowing_products`: the low half is the product modulo `2^(B * N)` and the high half
    /// the product divided by it; the low half is the product of `overflowing_mul`, and the high
    /// half is zero exactly when `overflowing_mul` reports no overflow; and `split_bits` at the
    /// full width returns the halves as they are.
    fn widening_products<const N: usize>() {
      let max = bigint::from_limbs(&[Limb::MAX; N], false);
      let root = max.sqrt();
      let mut operands = vec![
        BigInt::ZERO,
        BigInt::from(1u8),
        root.clone(),
        &root + 1u8,
        max.clone(),
        BigInt::from(Limb::MAX),
        bigint::from_limbs(&ones_below::<N>(N - 1), false),
        bigint::from_limbs(&boundary::<N>(N - 1), false),
      ];
      let mut rng = Rng(0x71de_2b0d ^ N as u64);
      let count = if cfg!(miri) { 4 } else { 64 };
      operands.extend((0..count).map(|_| bigint::from_limbs(&rng.limbs::<N>(), false)));
      let modulus = &max + 1u8;
      for a in &operands {
        for b in &operands {
          let product = a * b;
          let (Some(limbs_a), Some(limbs_b)) = (
            bigint::to_limbs_of::<Limb, N>(a, false),
            bigint::to_limbs_of(b, false),
          ) else {
            panic!("operands fit");
          };
          let (low, high) = widening_mul(&limbs_a, &limbs_b);
          assert_eq!(
            bigint::from_limbs(&low, false),
            &product % &modulus,
            "{a} * {b}"
          );
          assert_eq!(
            bigint::from_limbs(&high, false),
            &product / &modulus,
            "{a} * {b}"
          );
          let (wrapped, overflow) = overflowing_mul(&limbs_a, &limbs_b);
          assert_eq!((low, high != [0; N]), (wrapped, overflow), "{a} * {b}");
          assert_eq!(
            split_bits(&low, &high, B * N as u32),
            (low, high),
            "{a} * {b}"
          );
        }
      }
    }

    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn widening_mul_matches_big_integers() {
      widening_products::<1>();
      widening_products::<2>();
      widening_products::<3>();
      widening_products::<4>();
      widening_products::<5>();
      widening_products::<6>();
      widening_products::<7>();
      widening_products::<8>();
      // No limbs hold only zero, whose product is two empty halves.
      assert_eq!(widening_mul::<0>(&[], &[]), ([], []));
      // Zero bits hold only zero, which splits into two zeros.
      assert_eq!(split_bits::<0>(&[], &[], 0), ([], []));
      assert_eq!(split_bits(&[0; 1], &[0; 1], 0), ([0; 1], [0; 1]));
      assert_eq!(split_bits(&[0; 3], &[0; 3], 0), ([0; 3], [0; 3]));
    }

    /// Checks `widening_mul` against `num-bigint` at operands of every pair of significant lengths
    /// in `N` limbs, from zero, which has none, to `N`: the lowest limbs all ones, the top limb
    /// alone one, and random limbs below a nonzero top limb, with every limb above the top one
    /// zero. So either operand ends below the other, or below the array, by any number of limbs.
    fn significant_products<const N: usize>() {
      let mut rng = Rng(0x5191_f1ca ^ N as u64);
      let count = if cfg!(miri) { 1 } else { 4 };
      // The operands of `length` significant limbs.
      let mut operands = |length: usize| {
        let mut values = vec![ones_below::<N>(length)];
        if length > 0 {
          values.push(boundary::<N>(length - 1));
          values.extend((0..count).map(|_| rng.significant::<N>(length)));
        }
        values
      };
      let modulus = bigint::from_limbs(&[Limb::MAX; N], false) + 1u8;
      let half = |value: BigInt| bigint::to_limbs_of::<Limb, N>(&value, false).expect("fits");
      for left in 0..=N {
        let lefts = operands(left);
        for right in 0..=N {
          let rights = operands(right);
          for x in &lefts {
            for y in &rights {
              let product = bigint::from_limbs(x, false) * bigint::from_limbs(y, false);
              assert_eq!(
                widening_mul(x, y),
                (half(&product % &modulus), half(&product / &modulus)),
                "{x:?} * {y:?}"
              );
            }
          }
        }
      }
    }

    /// `widening_mul` against `num-bigint` at every pair of significant lengths of its operands, in
    /// one limb to eight and in sixteen, or under Miri in one to four.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn widening_mul_over_every_significant_length() {
      significant_products::<1>();
      significant_products::<2>();
      significant_products::<3>();
      significant_products::<4>();
      if !cfg!(miri) {
        significant_products::<5>();
        significant_products::<6>();
        significant_products::<7>();
        significant_products::<8>();
        significant_products::<16>();
      }
    }

    /// `multiply` against `multiply_basecase` and `num-bigint` at each set of [`LOWERED`] and at
    /// `THRESHOLDS`: every pair of lengths from 1 to 6 limbs with structured operands and 20 draws
    /// (2 under Miri), and 100 draws (5 under Miri) up to 40 limbs, each in a `Vec` of `an + bn`
    /// limbs with a scratch of exactly `multiply_need(an, bn, t)`.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn karatsuba_products() {
      let mut rng = Rng(0x2a4a_75ba);
      let (small_draws, wide_draws) = if cfg!(miri) { (2, 5) } else { (20, 100) };
      let structured = |len: usize| -> Vec<Vec<Limb>> {
        let mut values = vec![vec![0; len], vec![Limb::MAX; len]];
        let mut one = vec![0; len];
        one[0] = 1;
        values.push(one);
        let mut top = vec![0; len];
        top[len - 1] = HIGH;
        values.push(top);
        if len >= 3 {
          let mut inside_zero = vec![Limb::MAX; len];
          inside_zero[len / 2] = 0;
          values.push(inside_zero);
        }
        values
      };
      let check = |ap: &[Limb], bp: &[Limb], t: Thresholds| {
        let (an, bn) = (ap.len(), bp.len());
        let expected = bigint::from_limbs(ap, false) * bigint::from_limbs(bp, false);
        let mut rp = vec![Limb::MAX; an + bn];
        let mut scratch = vec![Limb::MAX; multiply_need(an, bn, t)];
        multiply(&mut rp, ap, bp, &mut scratch, t);
        assert_eq!(
          bigint::from_limbs(&rp, false),
          expected,
          "{ap:x?} * {bp:x?}"
        );
        let mut plain = vec![Limb::MAX; an + bn];
        if an >= bn {
          multiply_basecase(&mut plain, ap, bp);
        } else {
          multiply_basecase(&mut plain, bp, ap);
        }
        assert_eq!(rp, plain, "{ap:x?} * {bp:x?}");
      };
      for t in LOWERED.into_iter().chain([THRESHOLDS]) {
        for an in 1..=6 {
          let lefts = structured(an);
          for bn in 1..=6 {
            let rights = structured(bn);
            for ap in &lefts {
              for bp in &rights {
                check(ap, bp, t);
              }
            }
            for _ in 0..small_draws {
              let ap: Vec<Limb> = (0..an).map(|_| rng.limb()).collect();
              let bp: Vec<Limb> = (0..bn).map(|_| rng.limb()).collect();
              check(&ap, &bp, t);
            }
          }
        }
        for _ in 0..wide_draws {
          let an = (rng.next() % 40) as usize + 1;
          let bn = (rng.next() % 40) as usize + 1;
          let mut ap: Vec<Limb> = (0..an).map(|_| rng.limb()).collect();
          let mut bp: Vec<Limb> = (0..bn).map(|_| rng.limb()).collect();
          if an >= 3 && rng.next().is_multiple_of(4) {
            ap[an / 2] = 0;
          }
          if bn >= 3 && rng.next().is_multiple_of(4) {
            bp[bn / 2] = 0;
          }
          check(&ap, &bp, t);
        }
      }
    }

    /// `widening_mul_in` in a storage of 16 limbs, at each set of [`LOWERED`], for every pair of
    /// significant lengths from the set's Karatsuba threshold to 16 (every 7th pair under Miri),
    /// in a slice of exactly `multiply_need(la, lb, t)` limbs: run once in all ones and once in
    /// zeros, it gives `num-bigint`'s product and leaves equal slices.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn widening_mul_in_exactly_its_working_space() {
      let mut rng = Rng(0x16ab_cdef);
      let modulus = bigint::from_limbs(&[Limb::MAX; 16], false) + 1u8;
      let half = |value: &BigInt| bigint::to_limbs_of::<Limb, 16>(value, false).expect("fits");
      for t in LOWERED {
        let mut pair = 0usize;
        for la in t.karatsuba..=16 {
          for lb in t.karatsuba..=16 {
            let index = pair;
            pair += 1;
            if cfg!(miri) && !index.is_multiple_of(7) {
              continue;
            }
            let (lhs, rhs) = (rng.significant::<16>(la), rng.significant::<16>(lb));
            let product = bigint::from_limbs(&lhs, false) * bigint::from_limbs(&rhs, false);
            let expected = (half(&(&product % &modulus)), half(&(&product / &modulus)));
            let need = multiply_need(la, lb, t);
            let mut ones = vec![Limb::MAX; need];
            let mut zeros = vec![0; need];
            for work in [&mut ones, &mut zeros] {
              assert_eq!(
                widening_mul_in(&lhs, &rhs, la, lb, work, t),
                expected,
                "{la} * {lb}"
              );
            }
            assert_eq!(ones, zeros, "{la} * {lb}");
          }
        }
      }
    }

    /// Checks `widening_mul` in a storage of 64 limbs at each pair of significant lengths from
    /// `lengths`, a draw and all ones each, against `num-bigint`. An array of 64 limbs of 128 bits
    /// is 1 KiB, which this function holds in its own frame.
    #[inline(never)]
    fn check_widening_mul_at_64(lengths: &[usize]) {
      let mut rng = Rng(0x64ca_7a50);
      let modulus = bigint::from_limbs(&[Limb::MAX; 64], false) + 1u8;
      let half = |value: &BigInt| bigint::to_limbs_of::<Limb, 64>(value, false).expect("fits");
      let values = |rng: &mut Rng, len: usize| [rng.significant::<64>(len), ones_below::<64>(len)];
      for &la in lengths {
        for lhs in values(&mut rng, la) {
          for &lb in lengths {
            for rhs in values(&mut rng, lb) {
              let product = bigint::from_limbs(&lhs, false) * bigint::from_limbs(&rhs, false);
              assert_eq!(
                widening_mul(&lhs, &rhs),
                (half(&(&product % &modulus)), half(&(&product / &modulus))),
                "{la} * {lb}"
              );
            }
          }
        }
      }
    }

    /// `widening_mul` in a storage of 64 limbs across the Karatsuba threshold: pairs of `{1, k - 1,
    /// k, k + 1, 48, 63, 64}` (`{1, k, k + 1}` under Miri), each a draw and all ones, against
    /// `num-bigint`.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn widening_mul_at_the_real_thresholds() {
      let k = THRESHOLDS.karatsuba;
      if cfg!(miri) {
        check_widening_mul_at_64(&[1, k, k + 1]);
      } else {
        check_widening_mul_at_64(&[1, k - 1, k, k + 1, 48, 63, 64]);
      }
    }

    /// The working space of `widening_mul`, `overflowing_mul` and `overflowing_pow` holds every
    /// need of its width, with no product computed: for each storage of up to 1024 limbs (64 under
    /// Miri), the largest `multiply_need` over `1 <= lb <= la <= n`, kept as a running maximum, and
    /// `square_need` are at most `product_bound`, `overflowing_mul`'s three cases are at most
    /// `overflowing_mul_bound`, and each bound is at most its shell's arrays; beyond, at a stride
    /// up to 8192 limbs, `multiply_need`, `square_need`, `low_product_need` and the `n + 1` case
    /// stay within their bounds. `widening_mul_matches_big_integers` names the product with no
    /// limbs, so that the build of the tests compiles the shell at `N = 0`, where its constants
    /// hold.
    #[test]
    fn products_within_their_bound() {
      assert_eq!(product_bound(0, THRESHOLDS), 0);
      assert_eq!(product_bound(1, THRESHOLDS), 0);
      assert_eq!(overflowing_mul_bound(0, THRESHOLDS), 0);
      assert_eq!(overflowing_pow_bound(0, THRESHOLDS), 0);
      let widest = if cfg!(miri) { 64 } else { 1024 };
      let mut largest: usize = 0;
      let k = THRESHOLDS.karatsuba;
      for n in 0..=widest {
        for lb in 1..=n {
          largest = largest.max(multiply_need(n, lb, THRESHOLDS));
        }
        let bound = product_bound(n, THRESHOLDS);
        assert!(largest <= bound, "{n} limbs");
        if n >= 1 {
          assert!(square_need(n, THRESHOLDS) <= bound, "{n} limbs");
        }
        assert!(bound <= widening_mul_fast_arrays(n) * n, "{n} limbs");
        assert!(
          widening_mul_shell_bound(n) <= widening_mul_arrays(n) * n,
          "{n} limbs"
        );
        let ovf_bound = overflowing_mul_bound(n, THRESHOLDS);
        if n >= k {
          let mut ovf_largest = largest.max(low_product_need(n, THRESHOLDS));
          for la in k..=n + 1 - k {
            ovf_largest = ovf_largest.max(n + 1 + multiply_need(la, n + 1 - la, THRESHOLDS));
          }
          assert!(ovf_largest <= ovf_bound, "{n} limbs");
        }
        assert!(ovf_bound <= overflowing_mul_fast_arrays(n) * n, "{n} limbs");
        assert!(
          overflowing_mul_shell_bound(n) <= overflowing_mul_arrays(n) * n,
          "{n} limbs"
        );
        assert!(
          overflowing_pow_bound(n, THRESHOLDS) <= overflowing_pow_fast_arrays(n) * n,
          "{n} limbs"
        );
        assert!(
          overflowing_pow_bound(n, overflowing_pow_thresholds(n))
            <= overflowing_pow_arrays(n) * n,
          "{n} limbs"
        );
      }
      for n in (1024..=8192).step_by(37) {
        for lb in [
          1,
          32,
          n / 3,
          n / 2,
          n / 2 + 1,
          2 * n / 3 + 1,
          3 * n / 4 + 1,
          n - 1,
          n,
        ] {
          assert!(
            multiply_need(n, lb, THRESHOLDS) <= product_bound(n, THRESHOLDS),
            "{n} * {lb}"
          );
        }
        assert!(
          square_need(n, THRESHOLDS) <= product_bound(n, THRESHOLDS),
          "{n} limbs"
        );
        assert!(
          product_bound(n, THRESHOLDS) <= widening_mul_fast_arrays(n) * n,
          "{n} limbs"
        );
        assert!(
          widening_mul_shell_bound(n) <= widening_mul_arrays(n) * n,
          "{n} limbs"
        );
        let ovf_bound = overflowing_mul_bound(n, THRESHOLDS);
        assert!(low_product_need(n, THRESHOLDS) <= ovf_bound, "{n} limbs");
        assert!(
          n + 1 + multiply_need(n / 2, n + 1 - n / 2, THRESHOLDS) <= ovf_bound,
          "{n} limbs"
        );
        assert!(ovf_bound <= overflowing_mul_fast_arrays(n) * n, "{n} limbs");
        assert!(
          overflowing_mul_shell_bound(n) <= overflowing_mul_arrays(n) * n,
          "{n} limbs"
        );
      }
    }

    /// `square` against `multiply(x, x)` and `num-bigint` at every length from 1 to 40 (12 under
    /// Miri) at each set of [`LOWERED`], in a slice of exactly `square_need(n, t)` limbs: run once
    /// in all ones and once in zeros, it gives equal slices.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn squares_against_products() {
      let mut rng = Rng(0x504a_2e32);
      let max_len = if cfg!(miri) { 12 } else { 40 };
      for t in LOWERED {
        for n in 1..=max_len {
          let mut alternating = vec![0; n];
          for (i, limb) in alternating.iter_mut().enumerate() {
            if i.is_multiple_of(2) {
              *limb = Limb::MAX;
            }
          }
          let draw: Vec<Limb> = (0..n).map(|_| rng.limb()).collect();
          for ap in [vec![Limb::MAX; n], alternating, draw] {
            let big = bigint::from_limbs(&ap, false);
            let expected = &big * &big;
            let mut mul_rp = vec![Limb::MAX; 2 * n];
            let mut mul_ws = vec![Limb::MAX; multiply_need(n, n, t)];
            multiply(&mut mul_rp, &ap, &ap, &mut mul_ws, t);
            let need = square_need(n, t);
            let mut ones = vec![Limb::MAX; need];
            let mut zeros = vec![0; need];
            for work in [&mut ones, &mut zeros] {
              let mut sq_rp = vec![Limb::MAX; 2 * n];
              square(&mut sq_rp, &ap, work, t);
              assert_eq!(bigint::from_limbs(&sq_rp, false), expected, "{ap:x?}^2");
              assert_eq!(sq_rp, mul_rp, "{ap:x?}^2");
            }
            assert_eq!(ones, zeros, "square length {n}");
          }
        }
      }
    }

    /// Checks `overflowing_pow_in` in a storage of `N` limbs in exactly `overflowing_pow_need`,
    /// at `THRESHOLDS`, against `num-bigint`, including bases `2^(B * k)` that wrap to zero.
    #[inline(never)]
    fn check_powers_in_exactly_their_working_space<const N: usize>() {
      let mut rng = Rng(0x90a1_b2c3 ^ N as u64);
      let max = bigint::max(B * N as u32, false);
      let mut lengths = vec![1, 2, N / 4, N / 2, N];
      lengths.retain(|&len| (1..=N).contains(&len));
      lengths.sort_unstable();
      lengths.dedup();
      for len in lengths {
        let mut two_top = [0; N];
        two_top[len - 1] = 2;
        let mut high_top = [0; N];
        high_top[len - 1] = HIGH;
        let mut draw = rng.significant::<N>(len);
        if len == 1 && draw[0] <= 1 {
          draw[0] = 3;
        }
        for base in [two_top, high_top, ones_below::<N>(len), draw] {
          let big_base = bigint::from_limbs(&base, false);
          for exp in [2, 3, 5, 6, 7, 13, 64, 1000] {
            let need = overflowing_pow_need(len, exp, N, THRESHOLDS);
            let mut ones = vec![Limb::MAX; need];
            let (power, overflow) = overflowing_pow_in(&base, len, exp, &mut ones, THRESHOLDS);
            assert_eq!(
              (bigint::from_limbs(&power, false), overflow),
              bigint::pow_bits(&big_base, exp, B * N as u32, &BigInt::ZERO, &max),
              "len={len}, exp={exp}"
            );
          }
        }
      }
      for k in 1..N {
        let base = boundary::<N>(k);
        let exp = (N / k + 1) as u32;
        let need = overflowing_pow_need(k + 1, exp, N, THRESHOLDS);
        let mut ones = vec![Limb::MAX; need];
        assert_eq!(
          overflowing_pow_in(&base, k + 1, exp, &mut ones, THRESHOLDS),
          ([0; N], true),
          "2^({B} * {k})^{exp}"
        );
      }
    }

    /// `overflowing_pow_in` in storages of 8 and 64 limbs (8 under Miri) in exactly
    /// `overflowing_pow_need`, at `THRESHOLDS`, against `num-bigint`.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn powers_in_exactly_their_working_space() {
      check_powers_in_exactly_their_working_space::<8>();
      if !cfg!(miri) {
        check_powers_in_exactly_their_working_space::<64>();
      }
    }

    /// `overflowing_pow` through the shell at one limb against the limb's own `overflowing_pow`,
    /// and at zero, one and exponent one in a multi-limb storage.
    #[test]
    fn overflowing_pow_through_the_shell() {
      let mut rng = Rng(0x01e7_5432);
      let mut limbs = vec![0, 1, 2, 3, HIGH, Limb::MAX];
      limbs.extend((0..8).map(|_| rng.limb()));
      for &a in &limbs {
        for exp in [0, 1, 2, 3, B - 1, B, B + 1, 1000, u32::MAX] {
          let (power, overflow) = a.overflowing_pow(exp);
          assert_eq!(
            overflowing_pow(&[a], exp),
            ([power], overflow),
            "{a}^{exp}"
          );
        }
      }
      assert_eq!(overflowing_pow(&[0; 4], 0), ([1, 0, 0, 0], false));
      assert_eq!(overflowing_pow(&[0; 4], 7), ([0; 4], false));
      assert_eq!(overflowing_pow(&[1, 0, 0, 0], 100), ([1, 0, 0, 0], false));
      assert_eq!(overflowing_pow(&[5, 0, 0, 0], 1), ([5, 0, 0, 0], false));
    }

    /// `low_product` against the low limbs of `multiply` at every length from 1 to 40 at each set
    /// of [`LOWERED`], in a slice of exactly `low_product_need(n, t)` limbs: run once in all ones
    /// and once in zeros, it gives equal slices.
    #[test]
    fn low_products() {
      let mut rng = Rng(0x1040_920d);
      let max_len = if cfg!(miri) { 16 } else { 40 };
      for t in LOWERED {
        for n in 1..=max_len {
          let draw_a: Vec<Limb> = (0..n).map(|_| rng.limb()).collect();
          let draw_b: Vec<Limb> = (0..n).map(|_| rng.limb()).collect();
          for (ap, bp) in [
            (vec![Limb::MAX; n], vec![Limb::MAX; n]),
            (draw_a, draw_b),
          ] {
            let mut full = vec![Limb::MAX; 2 * n];
            let mut mul_ws = vec![Limb::MAX; multiply_need(n, n, t)];
            multiply(&mut full, &ap, &bp, &mut mul_ws, t);
            let need = low_product_need(n, t);
            let mut ones = vec![Limb::MAX; need];
            let mut zeros = vec![0; need];
            for work in [&mut ones, &mut zeros] {
              let mut rp = vec![Limb::MAX; n];
              low_product(&mut rp, &ap, &bp, work, t);
              assert_eq!(rp, full[..n], "low length {n}");
            }
            assert_eq!(ones, zeros, "low length {n}");
          }
        }
      }
    }

    /// `overflowing_mul_in` in a storage of 16 limbs, at each set of [`LOWERED`], for pairs of
    /// significant lengths from the set's Karatsuba threshold (including sums of 15, 16, 17 and 18)
    /// in a slice of exactly `overflowing_mul_need` limbs, in all ones and in zeros, against
    /// `num-bigint`.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn overflowing_mul_in_exactly_its_working_space() {
      let mut rng = Rng(0x0f16_16ab);
      let max = bigint::from_limbs(&[Limb::MAX; 16], false);
      let modulus = &max + 1u8;
      let to_limbs = |value: &BigInt| bigint::to_limbs_of::<Limb, 16>(value, false).expect("fits");
      for t in LOWERED {
        let mut pair = 0usize;
        for la in t.karatsuba..=16 {
          for lb in t.karatsuba..=16 {
            let index = pair;
            pair += 1;
            if cfg!(miri) && !index.is_multiple_of(7) && !(15..=18).contains(&(la + lb)) {
              continue;
            }
            let (lhs, rhs) = (rng.significant::<16>(la), rng.significant::<16>(lb));
            let product = bigint::from_limbs(&lhs, false) * bigint::from_limbs(&rhs, false);
            let expected = (to_limbs(&(&product % &modulus)), product > max);
            let need = overflowing_mul_need(la, lb, 16, t);
            let mut ones = vec![Limb::MAX; need];
            let mut zeros = vec![0; need];
            for work in [&mut ones, &mut zeros] {
              assert_eq!(
                overflowing_mul_in(&lhs, &rhs, la, lb, work, t),
                expected,
                "{la} * {lb}"
              );
            }
            assert_eq!(ones, zeros, "{la} * {lb}");
          }
        }
      }
    }

    /// Checks `overflowing_mul` and `mul` in a storage of 64 limbs at `THRESHOLDS`, against
    /// `num-bigint`. An array of 64 limbs of 128 bits is 1 KiB, held in this frame alone.
    #[inline(never)]
    fn check_overflowing_mul_at_64() {
      let mut rng = Rng(0x640f_1040);
      let max = bigint::from_limbs(&[Limb::MAX; 64], false);
      let modulus = &max + 1u8;
      let to_limbs = |value: &BigInt| bigint::to_limbs_of::<Limb, 64>(value, false).expect("fits");
      let k = THRESHOLDS.karatsuba;
      let mut pairs = vec![
        (k, 63 - k),
        (k, 64 - k),
        (32, 32),
        (k, 65 - k),
        (32, 33),
        (33, 32),
        (33, 33),
        (32, 34),
        (64, 64),
        (1, 64),
        (64, 1),
        (2, 64),
        (64, 2),
        (k - 1, 64),
        (64, k - 1),
      ];
      if cfg!(miri) {
        pairs.truncate(9);
      }
      for (la, lb) in pairs {
        for (lhs, rhs) in [
          (boundary::<64>(la - 1), boundary::<64>(lb - 1)),
          (ones_below::<64>(la), ones_below::<64>(lb)),
          (rng.significant::<64>(la), rng.significant::<64>(lb)),
        ] {
          let product = bigint::from_limbs(&lhs, false) * bigint::from_limbs(&rhs, false);
          let expected_limbs = to_limbs(&(&product % &modulus));
          let expected_overflow = product > max;
          let (got, overflow) = overflowing_mul(&lhs, &rhs);
          assert_eq!((got, overflow), (expected_limbs, expected_overflow), "{la} * {lb}");
          if !expected_overflow {
            assert_eq!(mul(&lhs, &rhs), expected_limbs, "mul {la} * {lb}");
          }
        }
      }
    }

    /// `overflowing_mul` and `mul` in a storage of 64 limbs across the Karatsuba threshold: sums of
    /// `N - 1`, `N`, `N + 1`, `N + 2` and `2N`, and short operands of 1, 2 and `k - 1` limbs by 64,
    /// against `num-bigint`.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn overflowing_mul_at_the_real_thresholds() {
      check_overflowing_mul_at_64();
    }

    /// Checks `widening_mul` and `overflowing_mul` in a storage of 300 limbs at `THRESHOLDS.toom4`
    /// and its two neighbours, against `num-bigint`. An array of 300 limbs of 128 bits is
    /// 4.8 KiB, held in this frame alone.
    #[inline(never)]
    fn check_toom4_at_300() {
      let mut rng = Rng(0x3007_00a4);
      let max = bigint::from_limbs(&[Limb::MAX; 300], false);
      let modulus = &max + 1u8;
      let to_limbs = |value: &BigInt| bigint::to_limbs_of::<Limb, 300>(value, false).expect("fits");
      let t = THRESHOLDS.toom4;
      for an in [t - 1, t, t + 1] {
        for bn in [3 * an.div_ceil(4) + 1, an] {
          for (lhs, rhs) in [
            (ones_below::<300>(an), ones_below::<300>(bn)),
            (rng.significant::<300>(an), rng.significant::<300>(bn)),
          ] {
            let product = bigint::from_limbs(&lhs, false) * bigint::from_limbs(&rhs, false);
            let low = to_limbs(&(&product % &modulus));
            let high = to_limbs(&(&product / &modulus));
            assert_eq!(widening_mul(&lhs, &rhs), (low, high), "{an} * {bn}");
            assert_eq!(
              overflowing_mul(&lhs, &rhs),
              (low, product > max),
              "overflowing {an} * {bn}"
            );
          }
        }
      }
    }

    /// `widening_mul` and `overflowing_mul` in a storage of 300 limbs across the Toom-4
    /// threshold, against `num-bigint`. Skipped under Miri.
    #[test]
    fn toom4_at_the_real_thresholds() {
      if cfg!(miri) {
        return;
      }
      check_toom4_at_300();
    }

    /// Checks `widening_mul` and `overflowing_mul` in a storage of 300 limbs at `THRESHOLDS.toom3`
    /// and its two neighbours, against `num-bigint`. An array of 300 limbs of 128 bits is
    /// 4.8 KiB, held in this frame alone.
    #[inline(never)]
    fn check_toom3_at_300() {
      let mut rng = Rng(0x3007_00a3);
      let max = bigint::from_limbs(&[Limb::MAX; 300], false);
      let modulus = &max + 1u8;
      let to_limbs = |value: &BigInt| bigint::to_limbs_of::<Limb, 300>(value, false).expect("fits");
      let t = THRESHOLDS.toom3;
      for an in [t - 1, t, t + 1] {
        for bn in [2 * an.div_ceil(3) + 1, an] {
          for (lhs, rhs) in [
            (ones_below::<300>(an), ones_below::<300>(bn)),
            (rng.significant::<300>(an), rng.significant::<300>(bn)),
          ] {
            let product = bigint::from_limbs(&lhs, false) * bigint::from_limbs(&rhs, false);
            let low = to_limbs(&(&product % &modulus));
            let high = to_limbs(&(&product / &modulus));
            assert_eq!(widening_mul(&lhs, &rhs), (low, high), "{an} * {bn}");
            assert_eq!(
              overflowing_mul(&lhs, &rhs),
              (low, product > max),
              "overflowing {an} * {bn}"
            );
          }
        }
      }
    }

    /// `widening_mul` and `overflowing_mul` in a storage of 300 limbs across the Toom-3
    /// threshold, against `num-bigint`. Skipped under Miri.
    #[test]
    fn toom3_at_the_real_thresholds() {
      if cfg!(miri) {
        return;
      }
      check_toom3_at_300();
    }

    fn division_by_every_power<const N: usize>() {
      let max = bigint::from_limbs(&[Limb::MAX; N], false);
      for value in [
        max.clone(),
        bigint::pow10(bigint::max_exp(&max)),
        BigInt::from(1u8),
        BigInt::ZERO,
      ] {
        let limbs = bigint::to_limbs_of::<Limb, N>(&value, false).expect("fits");
        // Beyond the largest power of ten that fits, the quotient is zero.
        for exp in 0..=bigint::max_exp(&max) + 2 {
          let power = bigint::pow10(exp);
          let (quotient, remainder) = div_rem_pow10(&limbs, exp);
          assert_eq!(bigint::from_limbs(&quotient, false), &value / &power);
          assert_eq!(bigint::from_limbs(&remainder, false), &value % &power);
        }
      }
    }

    #[test]
    fn div_rem_pow10_for_every_exponent() {
      division_by_every_power::<3>();
      division_by_every_power::<4>();
      division_by_every_power::<5>();
      division_by_every_power::<6>();
      division_by_every_power::<7>();
      division_by_every_power::<8>();
    }

    /// Each entry of `POW10_RECIPROCALS`, the power `10^k` at index `k - 1`, against `num-bigint`:
    /// the shifted power `d` has its top bit set and is `10^k` shifted left by the entry's shift,
    /// which together fix the shift, and the entry's reciprocal is `reciprocal(d)` and
    /// `(2^(2B) - 1) / d - 2^B`.
    #[test]
    fn powers_of_ten_have_their_reciprocals() {
      assert_eq!(POW10_RECIPROCALS.len(), MAX_STEP as usize);
      let numerator = (BigInt::from(1u8) << (2 * B)) - 1u8;
      let base = BigInt::from(1u8) << B;
      for k in 1..=MAX_STEP {
        let (d, shift, v) = POW10_RECIPROCALS[k as usize - 1];
        assert!(d >= HIGH, "10^{k}");
        assert_eq!(BigInt::from(d), bigint::pow10(k) << shift, "10^{k}");
        assert_eq!(v, reciprocal(d), "10^{k}");
        assert_eq!(
          BigInt::from(v),
          &numerator / BigInt::from(d) - &base,
          "10^{k}"
        );
      }
    }

    /// Checks `div_rem_limb_by` by each entry of `POW10_RECIPROCALS` against `num-bigint` at `N`
    /// limbs: zero, `MAX`, and two seeded draws of each length from one limb to `N`.
    fn division_by_each_power_of_ten<const N: usize>() {
      let mut rng = Rng(0x10f0_d1f5 ^ N as u64);
      let mut values = vec![[0; N], [Limb::MAX; N]];
      for length in 1..=N {
        values.extend([rng.significant::<N>(length), rng.significant::<N>(length)]);
      }
      for k in 1..=MAX_STEP {
        let (d, shift, v) = POW10_RECIPROCALS[k as usize - 1];
        let power = bigint::pow10(k);
        for value in &values {
          let big_value = bigint::from_limbs(value, false);
          let (quotient, remainder) = div_rem_limb_by(value, significant_limbs(value), d, shift, v);
          assert_eq!(
            (bigint::from_limbs(&quotient, false), BigInt::from(remainder)),
            (&big_value / &power, &big_value % &power),
            "{value:x?} / 10^{k}"
          );
        }
      }
    }

    #[test]
    fn division_by_each_power_of_ten_for_every_width() {
      division_by_each_power_of_ten::<1>();
      division_by_each_power_of_ten::<2>();
      division_by_each_power_of_ten::<3>();
      division_by_each_power_of_ten::<4>();
      division_by_each_power_of_ten::<8>();
    }

    fn digits_of_the_limits<const N: usize>() {
      for value in [[0; N], [Limb::MAX; N], boundary::<N>(N - 1)] {
        let expected = bigint::from_limbs(&value, false).to_string();
        // `DIGITS_PER_LIMB * N` bytes hold the digits of any `N` limbs.
        let mut buf = vec![0xff; DIGITS_PER_LIMB * N];
        let start = write_digits_into(&value, &mut buf);
        assert_eq!(&buf[start..], expected.as_bytes());

        // The digits read back, also with separators among them.
        let digits = expected.as_bytes();
        assert_eq!(push_digits(&[0; N], digits, 0, digits.len()), value);
        let separated: Vec<u8> = digits
          .iter()
          .flat_map(|&digit| [b'_', digit, b'.'])
          .collect();
        assert_eq!(push_digits(&[0; N], &separated, 0, separated.len()), value);
      }
    }

    #[test]
    fn digits_of_zero_and_max() {
      digits_of_the_limits::<3>();
      digits_of_the_limits::<4>();
      digits_of_the_limits::<5>();
      digits_of_the_limits::<6>();
      digits_of_the_limits::<7>();
      digits_of_the_limits::<8>();
      // The 155 digits of the largest value of 512 bits fill 155 bytes.
      let largest = [Limb::MAX; 512 / B as usize];
      let mut buf = [0; 155];
      assert_eq!(write_digits_into(&largest, &mut buf), 0);
      let expected = bigint::from_limbs(&largest, false).to_string();
      assert_eq!(&buf[..], expected.as_bytes());
    }

    #[test]
    fn resizing() {
      let value = [1, 2, 3];
      assert_eq!(resize::<3, 5>(&value), [1, 2, 3, 0, 0]);
      assert_eq!(checked_resize::<3, 5>(&value), Some([1, 2, 3, 0, 0]));
      assert_eq!(resize::<3, 2>(&value), [1, 2]);
      assert_eq!(checked_resize::<3, 2>(&value), None);
      assert_eq!(checked_resize::<3, 2>(&[1, 2, 0]), Some([1, 2]));
      assert_eq!(checked_resize::<5, 3>(&[1, 2, 3, 0, 0]), Some(value));
      assert_eq!(checked_resize::<5, 3>(&[1, 2, 3, 0, 1]), None);
      assert_eq!(
        checked_resize::<3, 3>(&[Limb::MAX; 3]),
        Some([Limb::MAX; 3])
      );
      // Unsigned limbs extend with zeros, whatever the top bit.
      assert_eq!(resize::<2, 3>(&[0, HIGH]), [0, HIGH, 0]);
    }

    /// A deterministic xorshift generator, so that a failure replays from the seed.
    struct Rng(u64);

    impl Rng {
      fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
      }

      /// A random limb: one draw, or two for a limb of more than 64 bits, the high half first.
      fn limb(&mut self) -> Limb {
        if B > 64 {
          ((self.next() as u128) << 64 | self.next() as u128) as Limb
        } else {
          self.next() as Limb
        }
      }

      /// A nonzero value with a random number of significant limbs, each random, zero or all
      /// ones, and a top limb of random bit length, which gives every normalization shift.
      fn limbs<const N: usize>(&mut self) -> [Limb; N] {
        let mut value = [0; N];
        let count = (self.next() % N as u64) as usize + 1;
        for limb in &mut value[..count] {
          *limb = match self.next() % 4 {
            0 => 0,
            1 => Limb::MAX,
            _ => self.limb(),
          };
        }
        value[count - 1] = (value[count - 1] >> (self.next() % u64::from(B))).max(1);
        value
      }

      /// A value of `length` significant limbs: each random, zero or all ones, the top one nonzero,
      /// and every limb above it zero. Zero has no significant limbs.
      fn significant<const N: usize>(&mut self, length: usize) -> [Limb; N] {
        let mut value = [0; N];
        for limb in &mut value[..length] {
          *limb = match self.next() % 4 {
            0 => 0,
            1 => Limb::MAX,
            _ => self.limb(),
          };
        }
        if let Some(top) = value[..length].last_mut() {
          *top = (*top).max(1);
        }
        value
      }
    }

    /// Thresholds lowered so that every level of every recursion runs on operands of a few limbs,
    /// each keeping the kernels' least lengths: Karatsuba 2, Toom-4's squaring 10, Toom-3's 5,
    /// the division by halves 4 and Hensel's 2.
    const LOWERED: [Thresholds; 3] = [
      Thresholds {
        karatsuba: 2,
        square_karatsuba: 2,
        low_product: 2,
        toom4: 4,
        square_toom4: 10,
        toom3: 3,
        square_toom3: 5,
        division_halves: 4,
        hensel_halves: 2,
        whole_inverse: 2,
        gcd_long: usize::MAX,
        gcdext_long: usize::MAX,
        hgcd: usize::MAX,
        matrix_strassen: usize::MAX,
      },
      Thresholds {
        karatsuba: 3,
        square_karatsuba: 3,
        low_product: 3,
        toom4: 5,
        square_toom4: 10,
        toom3: 4,
        square_toom3: 5,
        division_halves: 4,
        hensel_halves: 3,
        whole_inverse: 3,
        gcd_long: usize::MAX,
        gcdext_long: usize::MAX,
        hgcd: usize::MAX,
        matrix_strassen: usize::MAX,
      },
      Thresholds {
        karatsuba: 4,
        square_karatsuba: 4,
        low_product: 4,
        toom4: 8,
        square_toom4: 12,
        toom3: 6,
        square_toom3: 6,
        division_halves: 5,
        hensel_halves: 4,
        whole_inverse: 4,
        gcd_long: usize::MAX,
        gcdext_long: usize::MAX,
        hgcd: usize::MAX,
        matrix_strassen: usize::MAX,
      },
    ];

    /// Checks `div_rem(a, b)` against `num-bigint`.
    fn check_division<const N: usize>(a: &[Limb; N], b: &[Limb; N]) {
      let (quotient, remainder) = div_rem(a, b);
      let (big_a, big_b) = (bigint::from_limbs(a, false), bigint::from_limbs(b, false));
      assert_eq!(
        bigint::from_limbs(&quotient, false),
        &big_a / &big_b,
        "{a:x?} / {b:x?}"
      );
      assert_eq!(
        bigint::from_limbs(&remainder, false),
        &big_a % &big_b,
        "{a:x?} % {b:x?}"
      );
    }

    fn division_against_big_integers<const N: usize>() {
      // Structured operands: limb boundaries, all-ones runs, single limbs, and a top limb with
      // the high bit set or with only the low bit.
      let mut operands = vec![[0; N], boundary::<N>(0), [Limb::MAX; N]];
      for k in 1..N {
        operands.extend([boundary::<N>(k), ones_below::<N>(k)]);
        let mut top = ones_below::<N>(k);
        top[k] = HIGH;
        operands.push(top);
      }
      let mut seven = [0; N];
      seven[0] = 7;
      operands.push(seven);
      let operands = bigint::thin(operands);
      for a in &operands {
        for b in operands.iter().filter(|b| !is_zero(b)) {
          check_division(a, b);
        }
      }
      let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ N as u64);
      let count = if cfg!(miri) { 8 } else { 3000 };
      for _ in 0..count {
        let b = rng.limbs::<N>();
        let a = match rng.next() % 4 {
          0 => [Limb::MAX; N],
          _ => rng.limbs::<N>(),
        };
        check_division(&a, &b);
      }
    }

    #[test]
    fn division_against_big_integers_for_every_width() {
      division_against_big_integers::<1>();
      division_against_big_integers::<2>();
      division_against_big_integers::<3>();
      division_against_big_integers::<4>();
      division_against_big_integers::<5>();
      division_against_big_integers::<6>();
      division_against_big_integers::<7>();
      division_against_big_integers::<8>();
    }

    /// The add-back step of the schoolbook division, each reached exactly once and past the
    /// shortcut for a dividend below the divisor. Both divisors have three significant limbs: with
    /// two, the three-by-two step is exact for the whole window and nothing is ever added back.
    #[test]
    fn division_adds_back() {
      const MAX: Limb = Limb::MAX;
      // One step with shift 0. The three-by-two step gives 8 from the window's top three limbs, but
      // the divisor's lowest limb makes the subtraction borrow.
      let a = [MAX - 9, 7, 0, 4];
      let b = [MAX, 0, HIGH, 0];
      assert_eq!(div_rem(&a, &b), ([7, 0, 0, 0], [MAX - 2, 0, HIGH, 0]));
      check_division(&a, &b);
      // A divisor as wide as the dividend: one step, with shift `B - 1`, whose three-by-two step
      // gives 2.
      let a = [MAX - 2, 1, 2];
      let b = [MAX, 0, 1];
      assert_eq!(div_rem(&a, &b), ([1, 0, 0], [MAX - 1, 0, 1]));
      check_division(&a, &b);
    }

    /// Steps whose window has the divisor's top limb on top, where the quotient of the window's top
    /// two limbs by that limb does not fit a limb. The three-by-two step divides such a window as
    /// any other, since its top two limbs are below the divisor's pair, and gives `2^B - 2` and
    /// `2^B - 1`, each in one step: neither takes the branch for equal top limbs, which needs the
    /// top two limbs equal.
    fn division_with_equal_top_limbs() {
      const MAX: Limb = Limb::MAX;
      // One step: the window `(HIGH, 0, 0)`, whose top two limbs divided by `HIGH` give `2^B`, has
      // the quotient limb `2^B - 2`.
      let a = [0, 0, HIGH];
      let b = [MAX, HIGH, 0];
      assert_eq!(div_rem(&a, &b), ([MAX - 1, 0, 0], [MAX - 1, 2, 0]));
      check_division(&a, &b);
      // The same with `HIGH + 5` below the top limb, where the top two limbs divided by `HIGH` give
      // `2^B + 1`: the quotient limb is `2^B - 1`.
      let a = [7, HIGH + 5, HIGH];
      assert_eq!(div_rem(&a, &b), ([MAX, 0, 0], [6, 7, 0]));
      check_division(&a, &b);
    }

    /// Divisors whose top limb has 0, 1, `B / 2 - 1`, `B / 2`, `B - 2` and `B - 1` leading
    /// zeros, including the shift of zero, which shifts by nothing.
    #[test]
    fn division_for_every_normalization_shift() {
      for shift in [0, 1, B / 2 - 1, B / 2, B - 2, B - 1] {
        let top = Limb::MAX >> shift;
        let b = [Limb::MAX, 0, top];
        for a in [
          [Limb::MAX; 3],
          b,
          [0, 0, top],
          [1, 0, top],
          [Limb::MAX, Limb::MAX, top],
        ] {
          check_division(&a, &b);
        }
        let mut wide = [Limb::MAX; 8];
        wide[7] = top;
        check_division(&[Limb::MAX; 8], &wide);
        check_division(&[Limb::MAX; 8], &[Limb::MAX, top, 0, 0, 0, 0, 0, 0]);
      }
    }

    fn division_edges<const N: usize>() {
      let one = boundary::<N>(0);
      let max = [Limb::MAX; N];
      assert_eq!(div_rem(&max, &one), (max, [0; N]));
      assert_eq!(div_rem(&max, &max), (one, [0; N]));
      assert_eq!(div_rem(&[0; N], &max), ([0; N], [0; N]));
      // A dividend below the divisor, and equal to it, for a divisor as wide as the dividend.
      let mut divisor = ones_below::<N>(N - 1);
      divisor[N - 1] = 1;
      let mut below = divisor;
      below[0] -= 1;
      assert_eq!(div_rem(&below, &divisor), ([0; N], below));
      assert_eq!(div_rem(&divisor, &divisor), (one, [0; N]));
      // A divisor with leading zero limbs and one significant limb takes the single-limb
      // division.
      let mut seven = [0; N];
      seven[0] = 7;
      check_division(&max, &seven);
      // A divisor as wide as the dividend leaves one quotient limb.
      let mut wide = max;
      wide[N - 1] = 1;
      check_division(&max, &wide);
    }

    #[test]
    fn division_edges_for_every_width() {
      division_edges::<2>();
      division_edges::<3>();
      division_edges::<4>();
      division_edges::<5>();
      division_edges::<6>();
      division_edges::<7>();
      division_edges::<8>();
    }

    /// `reciprocal(d)` against `(2^(2B) - 1) / d - 2^B` in `num-bigint`: every divisor whose top
    /// bit is set for limbs of up to 16 bits, and for wider ones `HIGH`, `MAX`, `HIGH` with each
    /// other bit set and `MAX` with each other bit clear, the top `2^12` divisors, the divisors
    /// from `2^B - 2^24` up at a stride of 4093, where algorithm 3 wraps the sum that forms `v3`
    /// for limbs of 64 bits, for those limbs the first and the last divisor that each entry of its
    /// table serves, and seeded draws. `MAX` is the divisor that catches a plain operation where
    /// algorithm 3 wraps. The divisors are built in `u128`, so that no constant leaves a narrow
    /// limb.
    #[test]
    fn reciprocals_of_every_kind_of_divisor() {
      let numerator = (BigInt::from(1u8) << (2 * B)) - 1u8;
      let base = BigInt::from(1u8) << B;
      let check = |d: Limb| {
        assert_eq!(
          BigInt::from(reciprocal(d)),
          &numerator / BigInt::from(d) - &base,
          "{d:#x}"
        );
      };
      if B <= 16 {
        for d in HIGH..=Limb::MAX {
          check(d);
        }
        return;
      }
      check(HIGH);
      check(Limb::MAX);
      for k in 0..B - 1 {
        check(HIGH | 1 << k);
        check(Limb::MAX ^ 1 << k);
      }
      for k in 0u128..1 << 12 {
        check((Limb::MAX as u128 - k) as Limb);
      }
      for k in (0u128..1 << 24).step_by(4093) {
        check((Limb::MAX as u128 - k) as Limb);
      }
      if B == 64 {
        for t in 256u128..512 {
          check((t << 55) as Limb);
          check(((t << 55) | ((1 << 55) - 1)) as Limb);
        }
      }
      let mut rng = Rng(0x7ec1_9f0c);
      let count = if cfg!(miri) { 100 } else { 10_000 };
      for _ in 0..count {
        check(rng.limb() | HIGH);
      }
    }

    /// `div_2by1` against `num-bigint`, at the divisors `HIGH`, `HIGH + 1`, `MAX - 1`, `MAX` and
    /// seeded draws with the top bit set, the high limbs 0, 1, half the divisor and one below it,
    /// and the low limbs 0, 1, `MAX` and a draw.
    #[test]
    fn two_by_one_steps() {
      let mut rng = Rng(0x2b1d_1f5e);
      let mut divisors = vec![HIGH, HIGH + 1, Limb::MAX - 1, Limb::MAX];
      let count = if cfg!(miri) { 4 } else { 200 };
      divisors.extend((0..count).map(|_| rng.limb() | HIGH));
      for d in divisors {
        let (v, big_divisor) = (reciprocal(d), BigInt::from(d));
        for u1 in [0, 1, d / 2, d - 1] {
          for u0 in [0, 1, Limb::MAX, rng.limb()] {
            let dividend = bigint::from_limbs(&[u0, u1], false);
            let (quotient, remainder) = div_2by1(u1, u0, d, v);
            assert_eq!(
              (BigInt::from(quotient), BigInt::from(remainder)),
              (&dividend / &big_divisor, &dividend % &big_divisor),
              "{u1:#x}:{u0:#x} / {d:#x}"
            );
          }
        }
      }
    }

    /// Checks `div_rem_limb` against `num-bigint` at `N` limbs, at values of every significant
    /// length, so that it divides below `RECIPROCAL_LIMBS`, at it and above it for every limb type:
    /// zero, and one, `HIGH` and `MAX` in every limb, each limb boundary, each run of all-ones
    /// limbs from the lowest, and two seeded draws of each length; by 1, 2, 3, 7, `HIGH - 1`,
    /// `HIGH`, `HIGH + 1`, `MAX` and seeded draws.
    fn short_dividends_by_one_limb<const N: usize>() {
      let mut rng = Rng(0x5407_d1f5 ^ N as u64);
      let mut values = vec![[0; N], [1; N], [HIGH; N], [Limb::MAX; N]];
      for k in 0..N {
        values.extend([boundary::<N>(k), ones_below::<N>(k + 1)]);
      }
      for length in 0..=N {
        values.extend([rng.significant::<N>(length), rng.significant::<N>(length)]);
      }
      let mut divisors = vec![1, 2, 3, 7, HIGH - 1, HIGH, HIGH + 1, Limb::MAX];
      let count = if cfg!(miri) { 2 } else { 20 };
      divisors.extend((0..count).map(|_| rng.limb().max(1)));
      for value in &values {
        let big_value = bigint::from_limbs(value, false);
        for &divisor in &divisors {
          let big_divisor = BigInt::from(divisor);
          let (quotient, remainder) = div_rem_limb(value, divisor);
          assert_eq!(
            (bigint::from_limbs(&quotient, false), BigInt::from(remainder)),
            (&big_value / &big_divisor, &big_value % &big_divisor),
            "{value:x?} / {divisor:#x}"
          );
        }
      }
    }

    #[test]
    fn short_dividends_by_one_limb_for_every_width() {
      short_dividends_by_one_limb::<1>();
      short_dividends_by_one_limb::<2>();
      short_dividends_by_one_limb::<3>();
      short_dividends_by_one_limb::<4>();
    }

    /// A value of one significant limb divides as the limb itself, alone and under three zero
    /// limbs, through `div_rem_limb` and through `div_rem` by a divisor of one significant limb,
    /// against `num-bigint`: at `MAX / 1`, `MAX / MAX`, `1 / MAX`, `(MAX - 1) / MAX` and
    /// `HIGH / 3`, and at seeded draws.
    #[test]
    fn one_limb_divides_as_the_limb() {
      fn check<const N: usize>(x: Limb, d: Limb) {
        let mut value = [0; N];
        value[0] = x;
        let mut divisor = [0; N];
        divisor[0] = d;
        let (big_x, big_d) = (BigInt::from(x), BigInt::from(d));
        let expected = (&big_x / &big_d, &big_x % &big_d);
        let (quotient, remainder) = div_rem_limb(&value, d);
        assert_eq!(
          (bigint::from_limbs(&quotient, false), BigInt::from(remainder)),
          expected,
          "{x:#x} / {d:#x} in {N} limbs"
        );
        let (quotient, remainder) = div_rem(&value, &divisor);
        assert_eq!(
          (
            bigint::from_limbs(&quotient, false),
            bigint::from_limbs(&remainder, false)
          ),
          expected,
          "{x:#x} / {d:#x} in {N} limbs"
        );
      }
      let mut pairs = vec![
        (Limb::MAX, 1),
        (Limb::MAX, Limb::MAX),
        (1, Limb::MAX),
        (Limb::MAX - 1, Limb::MAX),
        (HIGH, 3),
      ];
      let mut rng = Rng(0x1ed1_f1b0);
      let count = if cfg!(miri) { 20 } else { 1000 };
      pairs.extend((0..count).map(|_| (rng.limb(), rng.limb().max(1))));
      for (x, d) in pairs {
        check::<1>(x, d);
        check::<4>(x, d);
      }
    }

    /// Checks `div_rem_limb_by` against `num-bigint` at `N` limbs and at every length from none to
    /// `N`, below `RECIPROCAL_LIMBS` too, where `div_rem_limb` never takes it and the powers of ten
    /// do: a seeded draw of each length and the length's limbs all ones, by 1, 3, 10, `HIGH`, `MAX`
    /// and seeded draws, each given as the division takes it.
    fn reciprocal_division_at_every_length<const N: usize>() {
      let mut rng = Rng(0xd1f5_b1e5 ^ N as u64);
      let mut divisors = vec![1, 3, 10, HIGH, Limb::MAX];
      let count = if cfg!(miri) { 2 } else { 20 };
      divisors.extend((0..count).map(|_| rng.limb().max(1)));
      for length in 0..=N {
        for value in [rng.significant::<N>(length), ones_below::<N>(length)] {
          let big_value = bigint::from_limbs(&value, false);
          for &divisor in &divisors {
            let shift = divisor.leading_zeros();
            let d = divisor << shift;
            let big_divisor = BigInt::from(divisor);
            let (quotient, remainder) = div_rem_limb_by(&value, length, d, shift, reciprocal(d));
            assert_eq!(
              (bigint::from_limbs(&quotient, false), BigInt::from(remainder)),
              (&big_value / &big_divisor, &big_value % &big_divisor),
              "{value:x?} / {divisor:#x}"
            );
          }
        }
      }
    }

    #[test]
    fn reciprocal_division_at_every_length_for_every_width() {
      reciprocal_division_at_every_length::<1>();
      reciprocal_division_at_every_length::<2>();
      reciprocal_division_at_every_length::<3>();
      reciprocal_division_at_every_length::<4>();
    }

    /// A zero divisor of one limb fails as native division does, before any reciprocal: four
    /// limbs take the reciprocal's path for every limb type.
    #[test]
    #[should_panic(expected = "attempt to divide by zero")]
    fn division_by_a_zero_limb_panics() {
      let _ = div_rem_limb(&[1, 2, 3, 4], 0);
    }

    /// A zero divisor of one limb fails for a zero value too, which the division of a short value
    /// would otherwise not divide at all.
    #[test]
    #[should_panic(expected = "attempt to divide by zero")]
    fn zero_by_a_zero_limb_panics() {
      let _ = div_rem_limb(&[0; 4], 0);
    }

    /// A divisor of no limbs is zero, and fails as native division does, before any limb is read.
    #[test]
    #[should_panic(expected = "attempt to divide by zero")]
    fn division_with_no_limbs_panics() {
      const NONE: [Limb; 0] = [];
      let _ = div_rem(&NONE, &NONE);
    }

    /// `reciprocal_pair` against `(2^(3B) - 1) / (d1 * 2^B + d0) - 2^B`, and `quotient_limb`
    /// against the division of the window by the pair, in `num-bigint`: the pairs `(HIGH, 0)`,
    /// `(HIGH, MAX)`, `(MAX, 0)`, `(MAX, MAX)` and seeded draws with the top bit set, and windows
    /// whose top two limbs are `(0, 0)`, `(0, MAX)`, one below the pair, `(d1, 0)` when `d0 > 0`
    /// and a seeded draw below the pair, over the low limbs 0, 1, `MAX` and a draw.
    #[test]
    fn quotient_limbs_against_big_integers() {
      let numerator = (BigInt::from(1u8) << (3 * B)) - 1u8;
      let base = BigInt::from(1u8) << B;
      let mut rng = Rng(0x3b2d_1f5e);
      let mut pairs = vec![
        (HIGH, 0),
        (HIGH, Limb::MAX),
        (Limb::MAX, 0),
        (Limb::MAX, Limb::MAX),
      ];
      let count = if cfg!(miri) { 20 } else { 2000 };
      pairs.extend((0..count).map(|_| (rng.limb() | HIGH, rng.limb())));
      for (d1, d0) in pairs {
        let divisor = bigint::from_limbs(&[d0, d1], false);
        let v = reciprocal_pair(d1, d0);
        assert_eq!(
          BigInt::from(v),
          &numerator / &divisor - &base,
          "({d1:#x}, {d0:#x})"
        );
        // The largest top below the pair, `(d1, d0) - 1`.
        let below = if d0 > 0 {
          (d1, d0 - 1)
        } else {
          (d1 - 1, Limb::MAX)
        };
        let mut tops = vec![(0, 0), (0, Limb::MAX), below, (rng.limb() % d1, rng.limb())];
        if d0 > 0 {
          tops.push((d1, 0));
        }
        for (u2, u1) in tops {
          for u0 in [0, 1, Limb::MAX, rng.limb()] {
            let window = bigint::from_limbs(&[u0, u1, u2], false);
            let (quotient, r1, r0) = quotient_limb(u2, u1, u0, d1, d0, v);
            assert_eq!(
              (BigInt::from(quotient), bigint::from_limbs(&[r0, r1], false)),
              (&window / &divisor, &window % &divisor),
              "({u2:#x}, {u1:#x}, {u0:#x}) / ({d1:#x}, {d0:#x})"
            );
          }
        }
      }
    }

    /// `divide_schoolbook` on slices against `num-bigint`: the returned limb above the limbs that
    /// it leaves from index `dn` is the quotient, and the limbs below `dn` are the remainder. The
    /// divisors have 2 to 6 limbs and the top bit set: all ones, `HIGH` above zero limbs, `HIGH`
    /// above zero limbs above `MAX`, and seeded draws. The dividends have from as many limbs to two
    /// more than twice as many: seeded draws, all ones, and draws whose top `dn` limbs are the
    /// divisor, one more where it has `dn` limbs, and one less, which make the returned limb 1, 1
    /// and 0 with no zero limb above the dividend. 300 cases for each divisor length, or 10 under
    /// Miri.
    #[test]
    fn schoolbook_against_big_integers() {
      let mut rng = Rng(0x5c4b_d1f5);
      let count = if cfg!(miri) { 10 } else { 300 };
      for dn in 2..=6 {
        for case in 0..count {
          // Each run of 20 cases takes every kind of divisor with every kind of dividend, at one
          // length of the dividend. Miri's 10 cases make no run, and take a length each.
          let nn = dn + (if cfg!(miri) { case } else { case / 20 }) % (dn + 3);
          let mut dp: Vec<Limb> = match case % 4 {
            0 => vec![Limb::MAX; dn],
            1 => vec![0; dn],
            2 => {
              let mut dp = vec![0; dn];
              dp[0] = Limb::MAX;
              dp
            }
            _ => (0..dn).map(|_| rng.limb()).collect(),
          };
          dp[dn - 1] |= HIGH;
          let kind = (case / 4) % 5;
          let mut np: Vec<Limb> = if kind == 1 {
            vec![Limb::MAX; nn]
          } else {
            (0..nn).map(|_| rng.limb()).collect()
          };
          if kind >= 2 {
            let top = &mut np[nn - dn..];
            top.copy_from_slice(&dp);
            if kind == 3 {
              // One more: the limbs below the lowest that is not all ones wrap to zero.
              let Some(i) = top.iter().position(|&limb| limb != Limb::MAX) else {
                // One more than all ones has `dn + 1` limbs.
                continue;
              };
              top[i] += 1;
              top[..i].fill(0);
            } else if kind == 4 {
              // One less: the limbs below the lowest that is not zero wrap to all ones.
              let i = top.iter().position(|&limb| limb != 0).expect("a nonzero divisor");
              top[i] -= 1;
              top[..i].fill(Limb::MAX);
            }
          }
          let (dividend, divisor) = (
            bigint::from_limbs(&np, false),
            bigint::from_limbs(&dp, false),
          );
          let high = divide_schoolbook(&mut np, &dp, reciprocal_pair(dp[dn - 1], dp[dn - 2]));
          let quotient = (BigInt::from(high) << (B * (nn - dn) as u32))
            + bigint::from_limbs(&np[dn..], false);
          assert_eq!(quotient, &dividend / &divisor, "{dividend:#x} / {divisor:#x}");
          assert_eq!(
            bigint::from_limbs(&np[..dn], false),
            &dividend % &divisor,
            "{dividend:#x} % {divisor:#x}"
          );
          match kind {
            2 | 3 => assert_eq!(high, 1, "{dividend:#x} / {divisor:#x}"),
            4 => assert_eq!(high, 0, "{dividend:#x} / {divisor:#x}"),
            _ => {}
          }
        }
      }
    }

    /// The three branches of a step of the schoolbook division at four limbs, through `div_rem`
    /// against their values and `num-bigint`.
    #[test]
    fn division_branches() {
      const MAX: Limb = Limb::MAX;
      let b = [MAX, 0, HIGH, 0];
      // The step gives 2 from the window's top three limbs, and the divisor's lowest limb makes the
      // subtraction borrow: it adds back.
      let a = [0, 0, 0, 1];
      assert_eq!(div_rem(&a, &b), ([1, 0, 0, 0], [1, MAX, HIGH - 1, 0]));
      check_division(&a, &b);
      // The window's top two limbs are the divisor's: the quotient limb is `2^B - 1`, and nothing
      // is added back.
      let a = [0, 0, 0, HIGH];
      assert_eq!(div_rem(&a, &b), ([MAX, 0, 0, 0], [MAX, 1, HIGH - 1, 0]));
      check_division(&a, &b);
      // The dividend's top three limbs are the divisor: the kernel's first comparison sets the
      // quotient's top limb.
      let a = [7, MAX, 0, HIGH];
      assert_eq!(div_rem(&a, &b), ([0, 1, 0, 0], [7, 0, 0, 0]));
      check_division(&a, &b);
    }

    /// A dividend of the divisor's bit length that is not below it holds the divisor once, with the
    /// difference as the remainder: under a top limb with its top bit set, under a narrow top limb,
    /// and a value by itself. A dividend with one more bit in its top limb divides by one division
    /// of its top limbs.
    #[test]
    fn dividends_of_the_divisor_bit_length() {
      const MAX: Limb = Limb::MAX;
      let (a, b) = ([MAX; 4], [1, 0, 0, HIGH]);
      assert_eq!(div_rem(&a, &b), ([1, 0, 0, 0], [MAX - 1, MAX, MAX, HIGH - 1]));
      check_division(&a, &b);
      let (a, b) = ([5, 0, 3], [7, 0, 2]);
      assert_eq!(div_rem(&a, &b), ([1, 0, 0], [MAX - 1, MAX, 0]));
      check_division(&a, &b);
      let a = [1, 2, 3];
      assert_eq!(div_rem(&a, &a), ([1, 0, 0], [0, 0, 0]));
      let (a, b) = ([0, 0, 2], [MAX, MAX, 1]);
      assert_eq!(div_rem(&a, &b), ([1, 0, 0], [1, 0, 0]));
      check_division(&a, &b);
    }

    /// Checks `div_rem` on `draws` equal-length pairs of `N` significant limbs, cycling the
    /// difference in leading zeros between the divisor and the dividend through `0..B`.
    fn check_equal_length_draws<const N: usize>(rng: &mut Rng, step: &mut u32, draws: usize) {
      for _ in 0..draws {
        let fewer = *step % B;
        *step += 1;
        let divisor_zeros = fewer + (rng.next() as u32 % (B - fewer));
        let dividend_zeros = divisor_zeros - fewer;
        let mut rhs = rng.significant::<N>(N);
        rhs[N - 1] = (rng.limb() | HIGH) >> divisor_zeros;
        let mut lhs = rng.significant::<N>(N);
        lhs[N - 1] = (rng.limb() | HIGH) >> dividend_zeros;
        if fewer == 0 && matches!(cmp(&lhs, &rhs), Ordering::Less) {
          (lhs, rhs) = (rhs, lhs);
        }
        check_division(&lhs, &rhs);
      }
    }

    /// Equal-length divisions across the boundary at `B / 2` bits: the one-limb estimate with an
    /// add-back, an exact estimate, the kernel from `B - 1` bits longer, and seeded draws across
    /// every count of leading zeros fewer for 2 to 8 limbs, against `num-bigint`.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn dividends_of_the_divisor_length() {
      const MAX: Limb = Limb::MAX;
      let (a, b) = ([0, HIGH], [MAX, HIGH >> 2]);
      assert_eq!(div_rem(&a, &b), ([3, 0], [3, (HIGH >> 2) - 3]));
      check_division(&a, &b);
      let (a, b) = ([5, HIGH], [0, HIGH >> 2]);
      assert_eq!(div_rem(&a, &b), ([4, 0], [5, 0]));
      check_division(&a, &b);
      let (a, b) = ([MAX, MAX], [MAX, 1]);
      check_division(&a, &b);
      let mut rng = Rng(0x0e01_e2a1);
      let mut step = 0u32;
      let draws = if cfg!(miri) { 2 } else { 20 };
      check_equal_length_draws::<2>(&mut rng, &mut step, draws);
      check_equal_length_draws::<3>(&mut rng, &mut step, draws);
      check_equal_length_draws::<4>(&mut rng, &mut step, draws);
      check_equal_length_draws::<5>(&mut rng, &mut step, draws);
      check_equal_length_draws::<6>(&mut rng, &mut step, draws);
      check_equal_length_draws::<7>(&mut rng, &mut step, draws);
      check_equal_length_draws::<8>(&mut rng, &mut step, draws);
    }

    /// `div_rem_in` in a slice of exactly `div_rem_need(ln, dn)` limbs, in a storage of 8 limbs,
    /// for every divisor length `dn` from 2 to 8 and dividend length `ln` from `dn` to 8, against
    /// `num-bigint`. Run once in a slice of all ones and once in a slice of zeros, it gives the
    /// same results and leaves the same limbs: it writes every limb of its need, and reads none
    /// before it has written it. The divisors are seeded draws with the top limb `MAX`, 1, `HIGH`
    /// and `MAX >> (B / 2)`, which take the shifts 0, `B - 1`, 0 and `B / 2`, and as drawn; a
    /// dividend of as many limbs as the divisor and below it is swapped with it. Five divisors for
    /// each pair of lengths, or under Miri one, which takes the five in turn.
    #[test]
    fn division_in_exactly_its_working_space() {
      let mut rng = Rng(0x0e4a_c7d1);
      let tops = [
        Some(Limb::MAX),
        Some(1),
        Some(HIGH),
        Some(Limb::MAX >> (B / 2)),
        None,
      ];
      for dn in 2..=8 {
        for ln in dn..=8 {
          let chosen = if cfg!(miri) {
            vec![tops[(dn + ln) % tops.len()]]
          } else {
            tops.to_vec()
          };
          for top in chosen {
            let mut rhs = rng.significant::<8>(dn);
            if let Some(top) = top {
              rhs[dn - 1] = top;
            }
            let mut lhs = rng.significant::<8>(ln);
            if ln == dn && matches!(cmp(&lhs, &rhs), Ordering::Less) {
              (lhs, rhs) = (rhs, lhs);
            }
            let (big_lhs, big_rhs) = (
              bigint::from_limbs(&lhs, false),
              bigint::from_limbs(&rhs, false),
            );
            let expected = (&big_lhs / &big_rhs, &big_lhs % &big_rhs);
            let need = div_rem_need(ln, dn, THRESHOLDS);
            let mut ones = vec![Limb::MAX; need];
            let mut zeros = vec![0; need];
            for work in [&mut ones, &mut zeros] {
              let (quotient, remainder) = div_rem_in(&lhs, &rhs, ln, dn, work, THRESHOLDS);
              assert_eq!(
                (
                  bigint::from_limbs(&quotient, false),
                  bigint::from_limbs(&remainder, false)
                ),
                expected,
                "{lhs:x?} / {rhs:x?}"
              );
            }
            assert_eq!(ones, zeros, "{lhs:x?} / {rhs:x?}");
          }
        }
      }
    }

    /// The working space of `div_rem` holds every need of its width, with no division computed: for
    /// each storage of up to 1024 limbs, or under Miri 64, the largest need of a divisor of two
    /// limbs or more and a dividend no shorter, kept as a running maximum, is at most the bound,
    /// and the bound at most the arrays that `div_rem` declares; beyond, at a stride up to 8192
    /// limbs, which a storage of narrow limbs has, the needs of the longest dividend by four
    /// divisor lengths. Below two limbs no divisor has two limbs, and the bound is 0:
    /// `no_limbs_divide_nothing` names the division with no limbs, so that the build of the tests
    /// compiles the shell at `N = 0`, where its constants hold.
    #[test]
    fn division_working_space_within_its_bound() {
      assert_eq!(div_rem_bound(0, THRESHOLDS), 0);
      assert_eq!(div_rem_bound(1, THRESHOLDS), 0);
      let widest = if cfg!(miri) { 64 } else { 1024 };
      let mut largest: usize = 0;
      let dh = THRESHOLDS.division_halves;
      for n in 0..=widest {
        for dn in 2..dh.min(n + 1) {
          largest = largest.max(div_rem_need(n, dn, THRESHOLDS));
        }
        if n >= dh {
          for dn in (dh..=n).step_by(7) {
            largest = largest.max(div_rem_need(n, dn, THRESHOLDS));
          }
          if n - dh >= 2 {
            largest = largest.max(div_rem_need(n, n - dh, THRESHOLDS));
          }
        }
        assert!(largest <= div_rem_bound(n, THRESHOLDS), "{n} limbs");
        assert!(
          div_rem_bound(n, THRESHOLDS) <= div_rem_arrays(n) * n,
          "{n} limbs"
        );
      }
      for n in (1024..=8192).step_by(37) {
        for dn in [2, n / 2, n - 1, n] {
          assert!(
            div_rem_need(n, dn, THRESHOLDS) <= div_rem_bound(n, THRESHOLDS),
            "{n} limbs by {dn}"
          );
        }
        assert!(
          div_rem_bound(n, THRESHOLDS) <= div_rem_arrays(n) * n,
          "{n} limbs"
        );
      }
    }

    /// Checks `div_rem` at each pair of significant lengths of `lengths` in a storage of 512 limbs,
    /// with seeded operands, swapped where the dividend is below the divisor. Where the lengths are
    /// equal, the dividend's top limb is all ones and the divisor's 1, so that the kernel divides
    /// them, and not the quotient one or the division of the top limbs. An array of 512 limbs of
    /// 128 bits is 8 KiB, which this function holds in its own frame.
    #[inline(never)]
    fn check_divisions_at_lengths(lengths: &[(usize, usize)]) {
      let mut rng = Rng(0x51de_d1f5);
      for &(ln, dn) in lengths {
        let (mut lhs, mut rhs) = (rng.significant::<512>(ln), rng.significant::<512>(dn));
        if ln == dn {
          lhs[ln - 1] = Limb::MAX;
          rhs[dn - 1] = 1;
        }
        if matches!(cmp(&lhs, &rhs), Ordering::Less) {
          (lhs, rhs) = (rhs, lhs);
        }
        check_division(&lhs, &rhs);
      }
    }

    /// `div_rem` in a storage of 512 limbs, whose three arrays pass the local buffer for every limb
    /// type: two and three limbs by two, half the buffer's limbs by one limb fewer, whose need is
    /// the buffer, and by as many, whose need is one limb more and takes the arrays, and the whole
    /// storage by two, 511 and 512 limbs; or under Miri the first four.
    #[test]
    fn short_operands_of_a_wide_storage() {
      let half = LOCAL_LIMBS / 2;
      let mut lengths = vec![(2, 2), (3, 2)];
      if half >= 2 {
        lengths.extend([(half, half - 1), (half, half)]);
      }
      if !cfg!(miri) {
        lengths.extend([(512, 2), (512, 511), (512, 512)]);
      }
      check_divisions_at_lengths(&lengths);
    }

    /// `divide_by_halves` at each set of [`LOWERED`], divisors of 4 to 30 limbs with the top bit
    /// set and quotients of 4 to 70 (every 9th divisor and 3 quotients under Miri), in a slice of
    /// exactly `divide_by_halves_need` limbs in all ones and in zeros, leaving equal slices,
    /// against `num-bigint`.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn divisions_by_halves() {
      let mut rng = Rng(0x2a1f_e50d);
      let dns: Vec<usize> = if cfg!(miri) {
        (4..=30).step_by(9).collect()
      } else {
        (4..=30).collect()
      };
      let mut pair = 0usize;
      for t in LOWERED {
        for &dn in &dns {
          let mut dp: Vec<Limb> = (0..dn).map(|_| rng.limb()).collect();
          dp[dn - 1] |= HIGH;
          let v = reciprocal_pair(dp[dn - 1], dp[dn - 2]);
          let big_d = bigint::from_limbs(&dp, false);
          let qns: Vec<usize> = if cfg!(miri) {
            vec![4, dn + 1, 70]
          } else {
            (4..=70).collect()
          };
          for qn in qns {
            let nn = dn + qn;
            let form = pair % 5;
            pair += 1;
            let num: Vec<Limb> = match form {
              0 => (0..nn).map(|_| rng.limb()).collect(),
              1 => vec![Limb::MAX; nn],
              _ => {
                let mut value: Vec<Limb> = (0..qn).map(|_| rng.limb()).collect();
                value.extend_from_slice(&dp);
                if form == 3 {
                  let _ = add_assign(&mut value[qn..], &[1]);
                } else if form == 4 {
                  let _ = sub_assign(&mut value[qn..], &[1]);
                }
                value
              }
            };
            let big_n = bigint::from_limbs(&num, false);
            let expected_q = &big_n / &big_d;
            let expected_r = &big_n % &big_d;
            let need = divide_by_halves_need(nn, dn, t);
            let mut ones = vec![Limb::MAX; need];
            let mut zeros = vec![0; need];
            for scratch in [&mut ones, &mut zeros] {
              let mut np = num.clone();
              let mut qp = vec![Limb::MAX; qn];
              let top = divide_by_halves(&mut qp, &mut np, &dp, v, scratch, t);
              qp.push(top);
              assert_eq!(bigint::from_limbs(&qp, false), expected_q, "{nn} / {dn}");
              assert_eq!(
                bigint::from_limbs(&np[..dn], false),
                expected_r,
                "{nn} % {dn}"
              );
            }
            assert_eq!(ones, zeros, "halves scratch {nn} / {dn}");
          }
        }
      }
    }

    /// `div_rem_in` in a storage of 80 limbs at each set of [`LOWERED`], for divisors from the
    /// set's threshold to 30 limbs and dividends of 8 to 30 limbs more, in a slice of exactly
    /// `div_rem_need` limbs in all ones and in zeros, against `num-bigint`.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn division_in_exactly_its_working_space_by_halves() {
      let mut rng = Rng(0x802a_1fe5);
      let tops = [
        Some(Limb::MAX),
        Some(1),
        Some(HIGH),
        Some(Limb::MAX >> (B / 2)),
        None,
      ];
      let step = if cfg!(miri) { 7 } else { 1 };
      for t in LOWERED {
        for dn in (t.division_halves..=30).step_by(step) {
          for extra in (8..=30).step_by(step) {
            let ln = dn + extra;
            let mut rhs = rng.significant::<80>(dn);
            if let Some(top) = tops[(dn + ln) % tops.len()] {
              rhs[dn - 1] = top;
            }
            let lhs = rng.significant::<80>(ln);
            let (big_lhs, big_rhs) = (
              bigint::from_limbs(&lhs, false),
              bigint::from_limbs(&rhs, false),
            );
            let expected = (&big_lhs / &big_rhs, &big_lhs % &big_rhs);
            let need = div_rem_need(ln, dn, t);
            for mut work in [vec![Limb::MAX; need], vec![0; need]] {
              let (quotient, remainder) = div_rem_in(&lhs, &rhs, ln, dn, &mut work, t);
              assert_eq!(
                (
                  bigint::from_limbs(&quotient, false),
                  bigint::from_limbs(&remainder, false)
                ),
                expected,
                "{ln} / {dn}"
              );
            }
          }
        }
      }
    }

    /// Checks `div_rem` in a storage of 256 limbs across the real threshold of the division by
    /// halves, against `num-bigint`. An array of 256 limbs of 128 bits is 4 KiB, held in this
    /// frame alone.
    #[inline(never)]
    fn check_division_by_halves_at_256() {
      let mut rng = Rng(0x256a_1fe5);
      let pairs: &[(usize, usize)] = if cfg!(miri) {
        &[(128, 64), (128, 63), (127, 64), (200, 100)]
      } else {
        &[
          (128, 64),
          (128, 63),
          (127, 64),
          (256, 64),
          (256, 128),
          (256, 192),
          (200, 100),
        ]
      };
      for &(ln, dn) in pairs {
        let mut rhs_mid = rng.significant::<256>(dn);
        rhs_mid[dn - 1] = (rng.limb() | HIGH) >> (B / 2);
        let lhs_draw = rng.significant::<256>(ln);
        check_division(&lhs_draw, &rhs_mid);
        let mut rhs_low = rng.significant::<256>(dn);
        rhs_low[dn - 1] = 1;
        check_division(&ones_below::<256>(ln), &rhs_low);
      }
    }

    /// `div_rem` in a storage of 256 limbs across the real threshold of the division by halves,
    /// against `num-bigint`.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn division_by_halves_at_the_real_thresholds() {
      check_division_by_halves_at_256();
    }

    /// Checks `round_div(value, divisor, mode)` against rounding by distance.
    fn check_rounding<const N: usize>(value: &[Limb; N], divisor: &[Limb; N]) {
      let (big_value, big_divisor) = (
        bigint::from_limbs(value, false),
        bigint::from_limbs(divisor, false),
      );
      let truncated = &big_value / &big_divisor;
      for mode in bigint::MODES {
        let (rounded, remainder, away) = round_div(value, divisor, mode);
        let expected = bigint::round(&big_value, &big_divisor, mode);
        let rounded = bigint::from_limbs(&rounded, false);
        assert_eq!(rounded, expected, "{value:x?} / {divisor:x?}, {mode:?}");
        assert_eq!(
          bigint::from_limbs(&remainder, false),
          &big_value % &big_divisor
        );
        assert_eq!(away, rounded != truncated);
      }
    }

    fn rounding_division<const N: usize>() {
      let mut rng = Rng(0x5eed_f00d ^ N as u64);
      let count = if cfg!(miri) { 4 } else { 400 };
      for _ in 0..count {
        let divisor = rng.limbs::<N>();
        // Values at and around the multiples of the divisor and the halfway points between
        // them.
        let big_divisor = bigint::from_limbs(&divisor, false);
        let quotient = bigint::from_limbs(&rng.limbs::<N>(), false) >> (B * N as u32 / 2);
        let base = &quotient * &big_divisor;
        let half = &big_divisor / 2u8;
        for offset in [
          BigInt::ZERO,
          BigInt::from(1u8),
          &half - 1u8,
          half.clone(),
          &half + 1u8,
          &big_divisor - 1u8,
        ] {
          if let Some(value) = bigint::to_limbs_of::<Limb, N>(&(&base + offset), false) {
            check_rounding(&value, &divisor);
          }
        }
        check_rounding(&rng.limbs::<N>(), &divisor);
      }
      // Even divisors, whose halfway points are ties, with an even and an odd quotient.
      let mut ten = [0; N];
      ten[0] = 10;
      for value in [5, 15, 25, 4, 6, 14, 16] {
        let mut limbs = [0; N];
        limbs[0] = value;
        check_rounding(&limbs, &ten);
      }
      check_rounding(&[Limb::MAX; N], &boundary::<N>(N - 1));
    }

    #[test]
    fn rounding_division_matches_rounding_by_distance() {
      rounding_division::<1>();
      rounding_division::<2>();
      rounding_division::<3>();
      rounding_division::<5>();
      rounding_division::<8>();
    }

    /// The widths at which the functions of a width are checked: 0, 1, `B - 1`, `B`, `B + 1`,
    /// `B * N - 1` and `B * N`, those that `N` limbs hold.
    fn widths<const N: usize>() -> Vec<u32> {
      let top = B * N as u32;
      let mut widths: Vec<u32> = [0, 1, B - 1, B, B + 1, top.saturating_sub(1), top]
        .into_iter()
        .filter(|&width| width <= top)
        .collect();
      widths.sort_unstable();
      widths.dedup();
      widths
    }

    fn widths_against_big_integers<const N: usize>() {
      // Above 4096 bits, which only limbs of more than 64 bits reach here, the values take no
      // path that narrower ones do not, and the time grows faster than the width.
      if B as usize * N > 4096 {
        return;
      }
      let widths = widths::<N>();
      let patterns = bigint::bit_patterns_of::<Limb, N>(&widths);
      let values: Vec<BigInt> = patterns
        .iter()
        .map(|pattern| bigint::from_limbs(pattern, false))
        .collect();
      for &bits in &widths {
        let max = bigint::max(bits, false);
        assert_eq!(bigint::from_limbs(&max_of_bits::<N>(bits), false), max);
        assert_eq!(
          bigint::to_limbs_of(&max, false),
          Some(max_of_bits::<N>(bits))
        );
        for (pattern, value) in patterns.iter().zip(&values) {
          assert_eq!(
            fits_bits(pattern, bits),
            *value <= max,
            "{pattern:x?} in {bits} bits"
          );
        }
      }
      assert_eq!(max_of_bits::<N>(0), [0; N]);
    }

    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn widths_match_big_integers() {
      widths_against_big_integers::<0>();
      widths_against_big_integers::<1>();
      widths_against_big_integers::<2>();
      widths_against_big_integers::<3>();
      widths_against_big_integers::<4>();
      widths_against_big_integers::<8>();
      widths_against_big_integers::<16>();
      widths_against_big_integers::<64>();
    }

    /// Checks the arithmetic of each width of `N` limbs against `num-bigint`: the result wrapped
    /// to the width, the overflow flag, and that the result has the width.
    fn arithmetic_bits_against_big_integers<const N: usize>() {
      let mut rng = Rng(0xa817_5eed ^ N as u64);
      for bits in bigint::arithmetic_widths(B, N) {
        let (min, max) = (bigint::min(bits, false), bigint::max(bits, false));
        // No limbs hold only zero, from which nothing random is drawn.
        let samples = bigint::arithmetic_samples(bits, B, &min, &max, || match N {
          0 => BigInt::ZERO,
          _ => bigint::from_limbs(&rng.limbs::<N>(), false),
        });
        let limbs: Vec<[Limb; N]> = samples
          .iter()
          .map(|value| bigint::to_limbs_of(value, false).expect("in range"))
          .collect();
        // `exact` is `lhs op rhs`, and `computed` its result in the layer.
        let check = |exact: BigInt, computed: ([Limb; N], bool), lhs: &BigInt, op, rhs: &BigInt| {
          let (result, overflow) = computed;
          assert_eq!(
            bigint::from_limbs(&result, false),
            bigint::wrap(&exact, bits, &min),
            "{lhs} {op} {rhs} in {bits} bits"
          );
          assert_eq!(
            overflow,
            exact < min || max < exact,
            "{lhs} {op} {rhs} in {bits} bits"
          );
          assert!(fits_bits(&result, bits), "{lhs} {op} {rhs} in {bits} bits");
        };
        let (zero, one) = (BigInt::ZERO, BigInt::from(1u8));
        for (a, limbs_a) in samples.iter().zip(&limbs) {
          assert_eq!(is_one(limbs_a), *a == one, "{a}");
          check(-a, overflowing_neg_bits(limbs_a, bits), &zero, '-', a);
          for (b, limbs_b) in samples.iter().zip(&limbs) {
            for (exact, op, computed) in [
              (a + b, '+', overflowing_add_bits(limbs_a, limbs_b, bits)),
              (a - b, '-', overflowing_sub_bits(limbs_a, limbs_b, bits)),
              (a * b, '*', overflowing_mul_bits(limbs_a, limbs_b, bits)),
            ] {
              check(exact, computed, a, op, b);
            }
          }
        }
      }
    }

    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn arithmetic_bits_match_big_integers() {
      arithmetic_bits_against_big_integers::<0>();
      arithmetic_bits_against_big_integers::<1>();
      arithmetic_bits_against_big_integers::<2>();
      arithmetic_bits_against_big_integers::<3>();
    }

    /// Checks `carrying_add_bits` and `borrowing_sub_bits` of each width of `N` limbs, without and
    /// with a carry or a borrow, against the steps that each replaces: an addition and, with a
    /// carry, a subtraction of the largest value of the width, or the reverse. With a carry or a
    /// borrow, also against `num-bigint`: the result wrapped to the width, the flag, and that the
    /// result has the width.
    fn carries_bits_against_big_integers<const N: usize>() {
      let mut rng = Rng(0xca22_5eed ^ N as u64);
      for bits in bigint::arithmetic_widths(B, N) {
        let (min, max) = (bigint::min(bits, false), bigint::max(bits, false));
        // No limbs hold only zero, from which nothing random is drawn.
        let samples = bigint::arithmetic_samples(bits, B, &min, &max, || match N {
          0 => BigInt::ZERO,
          _ => bigint::from_limbs(&rng.limbs::<N>(), false),
        });
        let limbs: Vec<[Limb; N]> = samples
          .iter()
          .map(|value| bigint::to_limbs_of(value, false).expect("in range"))
          .collect();
        let ones = max_of_bits::<N>(bits);
        // `exact` is `lhs op rhs op 1`, and `computed` its result in the layer.
        let check = |exact: BigInt, computed: ([Limb; N], bool), lhs: &BigInt, op, rhs: &BigInt| {
          let (result, overflow) = computed;
          assert_eq!(
            bigint::from_limbs(&result, false),
            bigint::wrap(&exact, bits, &min),
            "{lhs} {op} {rhs} {op} 1 in {bits} bits"
          );
          assert_eq!(
            overflow,
            exact < min || max < exact,
            "{lhs} {op} {rhs} {op} 1 in {bits} bits"
          );
          assert!(
            fits_bits(&result, bits),
            "{lhs} {op} {rhs} {op} 1 in {bits} bits"
          );
        };
        for (a, limbs_a) in samples.iter().zip(&limbs) {
          for (b, limbs_b) in samples.iter().zip(&limbs) {
            let (sum, overflow) = overflowing_add_bits(limbs_a, limbs_b, bits);
            let (difference, underflow) = overflowing_sub_bits(limbs_a, limbs_b, bits);
            assert_eq!(
              carrying_add_bits(limbs_a, limbs_b, false, bits),
              (sum, overflow),
              "{a} + {b} in {bits} bits"
            );
            assert_eq!(
              borrowing_sub_bits(limbs_a, limbs_b, false, bits),
              (difference, underflow),
              "{a} - {b} in {bits} bits"
            );
            // One more is the largest value less, and one less is the largest value more.
            let (carried, borrow) = overflowing_sub_bits(&sum, &ones, bits);
            let (borrowed, carry) = overflowing_add_bits(&difference, &ones, bits);
            let with_carry = carrying_add_bits(limbs_a, limbs_b, true, bits);
            let with_borrow = borrowing_sub_bits(limbs_a, limbs_b, true, bits);
            assert_eq!(
              with_carry,
              (carried, overflow || !borrow),
              "{a} + {b} + 1 in {bits} bits"
            );
            assert_eq!(
              with_borrow,
              (borrowed, underflow || !carry),
              "{a} - {b} - 1 in {bits} bits"
            );
            check(a + b + 1u8, with_carry, a, '+', b);
            check(a - b - 1u8, with_borrow, a, '-', b);
          }
        }
      }
    }

    /// `carrying_add_bits` and `borrowing_sub_bits` against the steps that they replace and
    /// against `num-bigint`, at the widths and the operands of the arithmetic of a width, zero
    /// bits and one bit among them, at no limbs to three.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn carrying_add_and_borrowing_sub_match_their_steps() {
      carries_bits_against_big_integers::<0>();
      carries_bits_against_big_integers::<1>();
      carries_bits_against_big_integers::<2>();
      carries_bits_against_big_integers::<3>();
    }

    /// Checks `add_signed_bits`, `sub_signed_bits` and `checked_signed_diff_bits` of each width of
    /// `N` limbs against `num-bigint`, at the unsigned and signed operands of the arithmetic of a
    /// width: the wrapped unsigned sum or difference, its `Ordering` relative to `0..2^bits`, and
    /// the checked two's complement difference of two unsigned values.
    fn mixed_signed_bits_against_big_integers<const N: usize>() {
      let mut rng = Rng(0x516e_d0ad ^ N as u64);
      for bits in bigint::arithmetic_widths(B, N) {
        let (u_min, u_max) = (bigint::min(bits, false), bigint::max(bits, false));
        let (s_min, s_max) = (bigint::min(bits, true), bigint::max(bits, true));
        let u_samples = bigint::arithmetic_samples(bits, B, &u_min, &u_max, || match N {
          0 => BigInt::ZERO,
          _ => bigint::from_limbs(&rng.limbs::<N>(), false),
        });
        let s_samples = bigint::arithmetic_samples(bits, B, &s_min, &s_max, || match N {
          0 => BigInt::ZERO,
          _ => bigint::from_limbs(&rng.limbs::<N>(), true),
        });
        let u_limbs: Vec<[Limb; N]> = u_samples
          .iter()
          .map(|value| bigint::to_limbs_of(value, false).expect("in range"))
          .collect();
        let s_limbs: Vec<[Limb; N]> = s_samples
          .iter()
          .map(|value| bigint::to_limbs_of(value, true).expect("in range"))
          .collect();
        let check_order =
          |exact: BigInt, computed: ([Limb; N], Ordering), lhs: &BigInt, op, rhs: &BigInt| {
            let (result, order) = computed;
            let expected_order = if exact < u_min {
              Ordering::Less
            } else if exact > u_max {
              Ordering::Greater
            } else {
              Ordering::Equal
            };
            assert_eq!(
              bigint::from_limbs(&result, false),
              bigint::wrap(&exact, bits, &u_min),
              "{lhs} {op} {rhs} in {bits} bits"
            );
            assert_eq!(order, expected_order, "{lhs} {op} {rhs} in {bits} bits");
            assert!(fits_bits(&result, bits), "{lhs} {op} {rhs} in {bits} bits");
          };
        for (a, x) in u_samples.iter().zip(&u_limbs) {
          for (b, y) in s_samples.iter().zip(&s_limbs) {
            check_order(a + b, add_signed_bits(x, y, bits), a, '+', b);
            check_order(a - b, sub_signed_bits(x, y, bits), a, '-', b);
          }
          for (b, y) in u_samples.iter().zip(&u_limbs) {
            let exact = a - b;
            let expected = (s_min <= exact && exact <= s_max)
              .then(|| bigint::to_limbs_of::<Limb, N>(&exact, true).expect("in range"));
            assert_eq!(
              checked_signed_diff_bits(x, y, bits),
              expected,
              "{a} - {b} signed in {bits} bits"
            );
          }
        }
      }
    }

    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn mixed_signed_bits_match_big_integers() {
      mixed_signed_bits_against_big_integers::<0>();
      mixed_signed_bits_against_big_integers::<1>();
      mixed_signed_bits_against_big_integers::<2>();
      mixed_signed_bits_against_big_integers::<3>();
    }

    /// Every pair of values of 0 to 5 bits, or under Miri of 0 to 3, for `add_signed_bits`,
    /// `sub_signed_bits` and `checked_signed_diff_bits` in `N` limbs, against `i64` arithmetic.
    /// Requires `N >= 1`.
    fn every_mixed_signed_of_a_few_bits<const N: usize>() {
      let unsigned_limbs = |value: i64| {
        let mut array = [0; N];
        array[0] = value as Limb;
        array
      };
      let signed_limbs = |value: i64| {
        let fill = if value < 0 { Limb::MAX } else { 0 };
        let mut array = [fill; N];
        array[0] = (value as i128) as Limb;
        array
      };
      let widest = if cfg!(miri) { 3 } else { 5 };
      for bits in 0..=widest {
        let u_max = (1i64 << bits) - 1;
        let (s_min, s_max) = match bits {
          0 => (0, 0),
          _ => (-(1i64 << (bits - 1)), (1i64 << (bits - 1)) - 1),
        };
        let order_of = |exact: i64| {
          if exact < 0 {
            Ordering::Less
          } else if exact > u_max {
            Ordering::Greater
          } else {
            Ordering::Equal
          }
        };
        for a in 0..=u_max {
          let x = unsigned_limbs(a);
          for b in s_min..=s_max {
            let y = signed_limbs(b);
            let sum = a + b;
            assert_eq!(
              add_signed_bits(&x, &y, bits),
              (unsigned_limbs(sum.rem_euclid(1 << bits)), order_of(sum)),
              "{a} + {b} in {bits} bits"
            );
            let diff = a - b;
            assert_eq!(
              sub_signed_bits(&x, &y, bits),
              (unsigned_limbs(diff.rem_euclid(1 << bits)), order_of(diff)),
              "{a} - {b} in {bits} bits"
            );
          }
          for b in 0..=u_max {
            let y = unsigned_limbs(b);
            let diff = a - b;
            let expected = (s_min <= diff && diff <= s_max).then(|| signed_limbs(diff));
            assert_eq!(
              checked_signed_diff_bits(&x, &y, bits),
              expected,
              "{a} - {b} signed in {bits} bits"
            );
          }
        }
      }
    }

    #[test]
    fn every_mixed_signed_operation_of_a_few_bits() {
      assert_eq!(add_signed_bits::<0>(&[], &[], 0), ([], Ordering::Equal));
      assert_eq!(sub_signed_bits::<0>(&[], &[], 0), ([], Ordering::Equal));
      assert_eq!(checked_signed_diff_bits::<0>(&[], &[], 0), Some([]));
      every_mixed_signed_of_a_few_bits::<1>();
      every_mixed_signed_of_a_few_bits::<2>();
    }

    /// Checks `extract_bits` in `N` limbs across widths up to `min(B * N, 128)` bits and valid
    /// starting positions of 128-bit source patterns, against the bit-by-bit model.
    fn extract_bits_against_bit_model<const N: usize>(sources: &[u128]) {
      let mut widths = bigint::arithmetic_widths(B, N);
      widths.extend([0, 1, 7, 8, 15, 16, 31, 32, 63, 64, 65, 127, 128]);
      widths.retain(|&bits| bits <= B * N as u32 && bits <= 128);
      widths.sort_unstable();
      widths.dedup();
      for bits in widths {
        let max_start = 128 - bits;
        let starts: Vec<u32> = if cfg!(miri) {
          let mut starts = vec![
            0,
            1,
            7,
            8,
            31,
            32,
            63,
            64,
            max_start.saturating_sub(1),
            max_start,
          ];
          starts.retain(|&s| s <= max_start);
          starts.sort_unstable();
          starts.dedup();
          starts
        } else {
          bigint::with_ends(
            (0..=max_start).step_by(7),
            [
              0,
              1,
              7,
              8,
              15,
              16,
              31,
              32,
              63,
              64,
              95,
              96,
              max_start.saturating_sub(1),
              max_start,
            ]
            .into_iter()
            .filter(|&s| s <= max_start),
          )
        };
        for &source in sources {
          for &start in &starts {
            let field = bigint::model::pattern(bits, |k| (source >> (start + k)) & 1 == 1);
            let expected: [Limb; N] = bigint::limbs_of_pattern(&field, false);
            let got = extract_bits::<N>(source, start, bits);
            assert_eq!(
              got,
              expected,
              "{source:#x} at {start}..{} in {N} limbs",
              start + bits
            );
            assert!(fits_bits(&got, bits));
          }
        }
      }
    }

    #[test]
    fn extract_bits_matches_bit_model() {
      const EMPTY_AT_END: [Limb; 0] = extract_bits::<0>(u128::MAX, 128, 0);
      const ONE_NIBBLE: [Limb; 1] = extract_bits::<1>(0xdead_beef, 12, 4);
      assert!(EMPTY_AT_END.is_empty());
      assert_eq!(ONE_NIBBLE, [0xb]);

      let sources = bigint::thin(bigint::structured_patterns(128));
      extract_bits_against_bit_model::<0>(&sources);
      extract_bits_against_bit_model::<1>(&sources);
      extract_bits_against_bit_model::<2>(&sources);
      extract_bits_against_bit_model::<3>(&sources);
      extract_bits_against_bit_model::<17>(&sources);
    }

    /// Asserts that `halves`, the low and the high half that the layer gives for `exact` at `bits`
    /// bits, are the remainder and the quotient of `exact` divided by `2^bits`, rounded down, and
    /// that both have `bits` bits.
    fn check_halves<const N: usize>(exact: &BigInt, halves: ([Limb; N], [Limb; N]), bits: u32) {
      let quotient = exact >> bits;
      let remainder = exact - (&quotient << bits);
      let (low, high) = halves;
      assert_eq!(
        (bigint::from_limbs(&low, false), bigint::from_limbs(&high, false)),
        (remainder, quotient),
        "{exact} in {bits} bits"
      );
      assert!(
        fits_bits(&low, bits) && fits_bits(&high, bits),
        "{exact} in {bits} bits"
      );
    }

    /// Checks `carrying_mul_bits` and `carrying_mul_add_bits` of each width of `N` limbs against
    /// `num-bigint`, at the operands of the arithmetic of a width: each pair `a` and `b` with the
    /// carry and the addend 0 and 0, the largest value twice, and `b` and `a`.
    fn carrying_products_against_big_integers<const N: usize>() {
      let mut rng = Rng(0xc0de_5eed ^ N as u64);
      for bits in bigint::arithmetic_widths(B, N) {
        let (min, max) = (bigint::min(bits, false), bigint::max(bits, false));
        // No limbs hold only zero, from which nothing random is drawn.
        let samples = bigint::arithmetic_samples(bits, B, &min, &max, || match N {
          0 => BigInt::ZERO,
          _ => bigint::from_limbs(&rng.limbs::<N>(), false),
        });
        let limbs: Vec<[Limb; N]> = samples
          .iter()
          .map(|value| bigint::to_limbs_of(value, false).expect("in range"))
          .collect();
        let (zero, top) = ([0; N], max_of_bits::<N>(bits));
        for (a, x) in samples.iter().zip(&limbs) {
          for (b, y) in samples.iter().zip(&limbs) {
            for (c, z, d, w) in [
              (&min, &zero, &min, &zero),
              (&max, &top, &max, &top),
              (b, y, a, x),
            ] {
              check_halves(&(a * b + c), carrying_mul_bits(x, y, z, bits), bits);
              check_halves(
                &(a * b + c + d),
                carrying_mul_add_bits(x, y, z, w, bits),
                bits,
              );
            }
          }
        }
      }
    }

    /// `carrying_mul_bits` and `carrying_mul_add_bits` against `num-bigint` at the widths and the
    /// operands of the arithmetic of a width, zero bits and one bit among them, at no limbs to
    /// three.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn carrying_products_match_big_integers() {
      carrying_products_against_big_integers::<0>();
      carrying_products_against_big_integers::<1>();
      carrying_products_against_big_integers::<2>();
      carrying_products_against_big_integers::<3>();
    }

    /// Every value of 0 to 3 bits, or under Miri of 0 to 2, as each operand, the carry and the
    /// addend of `carrying_mul_bits` and `carrying_mul_add_bits` in `N` limbs, against `u128`
    /// arithmetic. Requires `N >= 1`.
    fn every_carrying_product<const N: usize>() {
      let widest = if cfg!(miri) { 2 } else { 3 };
      // A value of at most 3 bits, in limb 0.
      let limbs = |value: u128| {
        let mut array = [0; N];
        array[0] = value as Limb;
        array
      };
      for bits in 0..=widest {
        let mask = (1u128 << bits) - 1;
        let halves = |exact: u128| (limbs(exact & mask), limbs(exact >> bits));
        for a in 0..=mask {
          for b in 0..=mask {
            for c in 0..=mask {
              let (x, y, z) = (limbs(a), limbs(b), limbs(c));
              assert_eq!(
                carrying_mul_bits(&x, &y, &z, bits),
                halves(a * b + c),
                "{a} * {b} + {c} in {bits} bits"
              );
              for d in 0..=mask {
                assert_eq!(
                  carrying_mul_add_bits(&x, &y, &z, &limbs(d), bits),
                  halves(a * b + c + d),
                  "{a} * {b} + {c} + {d} in {bits} bits"
                );
              }
            }
          }
        }
      }
    }

    #[test]
    fn every_carrying_product_of_three_bits() {
      every_carrying_product::<1>();
      every_carrying_product::<2>();
    }

    fn digits_into_a_slice<const N: usize>() {
      // Above 4096 bits, which only limbs of more than 64 bits reach here, the values take no
      // path that narrower ones do not, and the time grows faster than the width.
      if B as usize * N > 4096 {
        return;
      }
      let mut patterns = vec![[0; N], [Limb::MAX; N]];
      // Each limb boundary, or under Miri, which divides many limbs slowly, only the top one.
      let boundaries = if cfg!(miri) { N - 1..N } else { 0..N };
      for k in boundaries {
        patterns.extend([boundary::<N>(k), ones_below::<N>(k + 1)]);
      }
      for pattern in patterns {
        let expected = bigint::from_limbs(&pattern, false).to_string();
        // `(MAX_STEP + 1) * N` bytes hold every value, and so do exactly as many bytes as there
        // are digits.
        let mut buf = vec![0xff; (MAX_STEP as usize + 1) * N];
        let start = write_digits_into(&pattern, &mut buf);
        assert_eq!(&buf[start..], expected.as_bytes());
        let mut exact = vec![0xff; expected.len()];
        assert_eq!(write_digits_into(&pattern, &mut exact), 0);
        assert_eq!(exact, expected.as_bytes());
      }
    }

    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn digits_into_a_slice_for_every_width() {
      digits_into_a_slice::<1>();
      digits_into_a_slice::<2>();
      digits_into_a_slice::<3>();
      digits_into_a_slice::<4>();
      digits_into_a_slice::<8>();
      digits_into_a_slice::<16>();
      digits_into_a_slice::<64>();
      // `2^4096 - 1` has 1234 digits, and `2^512 - 1` has 155.
      let widest = [Limb::MAX; (WIDEST / B) as usize];
      let expected = bigint::from_limbs(&widest, false).to_string();
      assert_eq!(expected.len(), if WIDEST == 4096 { 1234 } else { 155 });
      let mut buf = vec![0; expected.len()];
      assert_eq!(write_digits_into(&widest, &mut buf), 0);
      assert_eq!(buf, expected.as_bytes());
    }

    /// A zero divisor fails as native division does, before any limb of it is read.
    #[test]
    #[should_panic(expected = "attempt to divide by zero")]
    fn division_by_zero_panics() {
      let _ = div_rem(&[1, 2, 3], &[0; 3]);
    }

    /// Checks the functions of a width that divide, round a quotient or relate two values, on `a`
    /// and `b` of `bits` bits, in `N` limbs `x` and `y`, against `num-bigint`: each result is the
    /// exact one, or that wrapped to the width with its overflow flag, and has the width. A zero
    /// divisor gives `None`.
    fn check_division_bits<const N: usize>(
      a: &BigInt,
      x: &[Limb; N],
      b: &BigInt,
      y: &[Limb; N],
      bits: u32,
    ) {
      let (min, max) = (bigint::min(bits, false), bigint::max(bits, false));
      let big = |limbs: &[Limb; N]| bigint::from_limbs(limbs, false);
      let zero = BigInt::ZERO;
      assert_eq!(
        big(&midpoint(x, y)),
        (a + b) / 2u8,
        "midpoint of {a} and {b}"
      );
      let difference = if a < b { b - a } else { a - b };
      assert_eq!(big(&abs_diff(x, y)), difference, "|{a} - {b}|");
      let divisor_g = big_gcd(a, b);
      assert_eq!(big(&gcd(x, y)), divisor_g, "gcd({a}, {b})");
      assert_eq!(
        big(&gcd_at(x, y, crate::layout::Work::Heap)),
        divisor_g,
        "gcd_at({a}, {b})"
      );
      let exact_lcm = big_lcm(a, b);
      let expected_lcm = (exact_lcm <= max).then_some(exact_lcm);
      assert_eq!(
        checked_lcm_bits(x, y, bits).map(|lcm| big(&lcm)),
        expected_lcm,
        "lcm({a}, {b}) in {bits} bits"
      );
      assert_eq!(
        checked_lcm_bits_at(x, y, bits, crate::layout::Work::Heap).map(|lcm| big(&lcm)),
        expected_lcm,
        "lcm_at({a}, {b}) in {bits} bits"
      );
      let expected_ext = big_extended_gcd(a, b);
      let (eg, ex, ey) = extended_gcd(x, y);
      assert_eq!(
        (
          big(&eg),
          bigint::from_limbs(&ex, true),
          bigint::from_limbs(&ey, true)
        ),
        expected_ext,
        "extended_gcd({a}, {b})"
      );
      assert_eq!(
        extended_gcd_at(x, y, crate::layout::Work::Heap),
        (eg, ex, ey),
        "extended_gcd_at({a}, {b})"
      );
      if bits != 1 {
        let (s_min, s_max) = (bigint::min(bits, true), bigint::max(bits, true));
        assert!(
          s_min <= expected_ext.1 && expected_ext.1 <= s_max,
          "x={0} in {bits} bits for ({a}, {b})",
          expected_ext.1
        );
        assert!(
          s_min <= expected_ext.2 && expected_ext.2 <= s_max,
          "y={0} in {bits} bits for ({a}, {b})",
          expected_ext.2
        );
      }
      let multiple = if *b == zero {
        *a == zero
      } else {
        a % b == zero
      };
      assert_eq!(is_multiple_of(x, y), multiple, "{a} % {b}");
      if *b == zero {
        assert_eq!(div_rem_bits(x, y, bits), None);
        assert_eq!(div_rem_euclid_bits(x, y, bits), None);
        assert_eq!(div_floor_bits(x, y, bits), None);
        assert_eq!(div_ceil_bits(x, y, bits), None);
        assert_eq!(next_multiple_of_bits(x, y, bits), None);
        assert_eq!(checked_div_exact_bits(x, y, bits), None);
        return;
      }
      let (quotient, remainder) = (a / b, a % b);
      let division = div_rem_bits(x, y, bits).expect("a nonzero divisor");
      assert_eq!(
        (big(&division.0), big(&division.1), division.2),
        (quotient.clone(), remainder.clone(), false),
        "{a} / {b} in {bits} bits"
      );
      assert_eq!(div_rem_euclid_bits(x, y, bits), Some(division));
      let rounded =
        |result: Option<([Limb; N], bool)>| result.map(|(value, flag)| (big(&value), flag));
      assert_eq!(
        rounded(div_floor_bits(x, y, bits)),
        Some((bigint::div_floor(a, b), false)),
        "floor({a} / {b})"
      );
      assert_eq!(
        rounded(div_ceil_bits(x, y, bits)),
        Some((bigint::div_ceil(a, b), false)),
        "ceil({a} / {b})"
      );
      let next = bigint::next_multiple_of(a, b);
      let (value, overflow) = next_multiple_of_bits(x, y, bits).expect("a nonzero divisor");
      assert_eq!(
        (big(&value), overflow),
        (bigint::wrap(&next, bits, &min), next > max),
        "the multiple of {b} from {a} in {bits} bits"
      );
      assert!(fits_bits(&value, bits), "{value:x?} in {bits} bits");
      assert_eq!(
        checked_div_exact_bits(x, y, bits).map(|exact| big(&exact)),
        (remainder == zero).then_some(quotient),
        "{a} / {b} exactly"
      );
    }

    /// The bases at which the logarithms of `N` limbs are checked: those below 2, which have none,
    /// powers of two, ten, bases of one limb and of two, and the largest value.
    fn bases<const N: usize>() -> Vec<(BigInt, [Limb; N])> {
      let one = BigInt::from(1u8);
      let limb = &one << B;
      let candidates = [
        BigInt::ZERO,
        one.clone(),
        BigInt::from(2u8),
        BigInt::from(3u8),
        BigInt::from(7u8),
        BigInt::from(10u8),
        BigInt::from(16u8),
        BigInt::from(259u16),
        BigInt::from(1000u16),
        &limb - 1u8,
        limb.clone(),
        &limb + 3u8,
        bigint::from_limbs(&[Limb::MAX; N], false),
      ];
      candidates
        .into_iter()
        .filter_map(|base| bigint::to_limbs_of(&base, false).map(|limbs| (base, limbs)))
        .collect()
    }

    /// Checks the powers, roots and logarithms of `a`, of `bits` bits, in `N` limbs `x`, and its
    /// next power of two, against `num-bigint`.
    fn check_powers_bits<const N: usize>(a: &BigInt, x: &[Limb; N], bits: u32) {
      let (min, max) = (bigint::min(bits, false), bigint::max(bits, false));
      let big = |limbs: &[Limb; N]| bigint::from_limbs(limbs, false);
      let exps = [
        0,
        1,
        2,
        3,
        bits.saturating_sub(1),
        bits,
        bits + 1,
        2 * bits + 1,
      ];
      for exp in exps.into_iter().chain([u32::MAX - 1, u32::MAX]) {
        let (value, overflow) = overflowing_pow_bits(x, exp, bits);
        assert_eq!(
          (big(&value), overflow),
          bigint::pow_bits(a, exp, bits, &min, &max),
          "{a}^{exp} in {bits} bits"
        );
        assert!(fits_bits(&value, bits), "{a}^{exp} in {bits} bits");
      }
      assert_eq!(big(&isqrt(x)), a.sqrt(), "the square root of {a}");
      assert_eq!(checked_isqrt(x), Some(isqrt(x)));
      assert_eq!(checked_nth_root(x, 0), None);
      for n in [1, 2, 3, 4, 7, bits, bits + 1, u32::MAX] {
        if n > 0 {
          assert_eq!(big(&nth_root(x, n)), a.nth_root(n), "the root {n} of {a}");
          assert_eq!(checked_nth_root(x, n), Some(nth_root(x, n)));
        }
      }
      let log2 = (*a > BigInt::ZERO).then(|| u32::try_from(a.bits() - 1).expect("a width"));
      assert_eq!(checked_ilog2(x), log2, "log2({a})");
      assert_eq!(
        checked_ilog10(x),
        bigint::ilog(a, &BigInt::from(10u8)),
        "log10({a})"
      );
      for (base, limbs) in bases::<N>() {
        assert_eq!(
          checked_ilog(x, &limbs),
          bigint::ilog(a, &base),
          "log({a}) to the base {base}"
        );
      }
      let power = bigint::next_power_of_two(a);
      let (value, overflow) = next_power_of_two_bits(x, bits);
      assert_eq!(
        (big(&value), overflow),
        (bigint::wrap(&power, bits, &min), power > max),
        "the power of two from {a} in {bits} bits"
      );
    }

    /// Checks the division, the powers, the roots and the logarithms of each width of `N` limbs
    /// against `num-bigint`, at the values of `bigint::arithmetic_samples` and their pairs.
    fn division_and_powers_against_big_integers<const N: usize>() {
      let mut rng = Rng(0xd1f1_5eed ^ N as u64);
      for bits in widths::<N>() {
        let (min, max) = (bigint::min(bits, false), bigint::max(bits, false));
        // No limbs hold only zero, from which nothing random is drawn.
        let samples = bigint::arithmetic_samples(bits, B, &min, &max, || match N {
          0 => BigInt::ZERO,
          _ => bigint::from_limbs(&rng.limbs::<N>(), false),
        });
        let limbs: Vec<[Limb; N]> = samples
          .iter()
          .map(|value| bigint::to_limbs_of(value, false).expect("in range"))
          .collect();
        for (a, x) in samples.iter().zip(&limbs) {
          check_powers_bits(a, x, bits);
          for (b, y) in samples.iter().zip(&limbs) {
            check_division_bits(a, x, b, y, bits);
          }
        }
      }
    }

    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn division_and_powers_of_a_width_match_big_integers() {
      division_and_powers_against_big_integers::<0>();
      division_and_powers_against_big_integers::<1>();
      division_and_powers_against_big_integers::<2>();
      division_and_powers_against_big_integers::<3>();
    }

    /// Checks the roots of `[Limb::MAX; N]`, which take the most Newton steps of `N` limbs, and of
    /// the perfect squares, cubes and fifth powers of `N` limbs with their neighbors, against
    /// `num-bigint`.
    fn roots_against_big_integers<const N: usize>() {
      // Above 4096 bits, which only limbs of more than 64 bits reach here, the values take no
      // path that narrower ones do not, and the time grows faster than the width.
      if B as usize * N > 4096 {
        return;
      }
      let largest = bigint::from_limbs(&[Limb::MAX; N], false);
      let one = BigInt::from(1u8);
      let mut values = vec![largest.clone()];
      for root in [
        BigInt::from(3u8),
        BigInt::from(10u8),
        BigInt::from(Limb::MAX),
        &one << B,
      ] {
        for n in [2, 3, 5] {
          let power = root.pow(n);
          values.extend([&power - 1u8, power.clone(), &power + 1u8]);
        }
      }
      for value in values.into_iter().filter(|value| *value <= largest) {
        let limbs: [Limb; N] = bigint::to_limbs_of(&value, false).expect("in range");
        assert_eq!(
          bigint::from_limbs(&isqrt(&limbs), false),
          value.sqrt(),
          "{value}"
        );
        // Degrees of more than one limb of 8 bits, which `nth_root` takes in limbs, and degrees
        // above the logarithm, whose root is one.
        for n in [2, 3, 5, 64, 255, 256, 300, 511, 1000, u32::MAX] {
          assert_eq!(
            bigint::from_limbs(&nth_root(&limbs, n), false),
            value.nth_root(n),
            "the root {n} of {value}"
          );
        }
      }
    }

    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn roots_match_big_integers() {
      roots_against_big_integers::<1>();
      roots_against_big_integers::<2>();
      roots_against_big_integers::<3>();
      roots_against_big_integers::<4>();
      roots_against_big_integers::<8>();
      roots_against_big_integers::<64>();
    }

    /// Checks the logarithms of `N` limbs at the powers of ten and the values below them, and at
    /// `[Limb::MAX; N]` to the bases of [`bases`], against `num-bigint`.
    fn logarithms_against_big_integers<const N: usize>() {
      let largest = bigint::from_limbs(&[Limb::MAX; N], false);
      let ten: [Limb; N] = bigint::to_limbs_of(&BigInt::from(10u8), false).expect("ten");
      for exp in bigint::exponents_by(bigint::max_exp(&largest), Limb::MAX.ilog10()) {
        let power: [Limb; N] = bigint::to_limbs_of(&bigint::pow10(exp), false).expect("in range");
        assert_eq!(checked_ilog10(&power), Some(exp), "log10(10^{exp})");
        assert_eq!(checked_ilog(&power, &ten), Some(exp), "log10(10^{exp})");
        if exp > 0 {
          let below = overflowing_sub(&power, &one()).0;
          assert_eq!(checked_ilog10(&below), Some(exp - 1), "log10(10^{exp} - 1)");
        }
      }
      for (base, limbs) in bases::<N>() {
        assert_eq!(
          checked_ilog(&[Limb::MAX; N], &limbs),
          bigint::ilog(&largest, &base),
          "log({largest}) to the base {base}"
        );
      }
    }

    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn logarithms_match_big_integers() {
      logarithms_against_big_integers::<1>();
      logarithms_against_big_integers::<2>();
      logarithms_against_big_integers::<3>();
      logarithms_against_big_integers::<8>();
    }

    /// No limbs hold only zero: every divisor is zero, so every division gives `None`; zero is a
    /// multiple of zero; `0^0`, one, and the power of two of zero overflow zero bits; and zero has
    /// no logarithm.
    #[test]
    fn no_limbs_divide_nothing() {
      const NONE: [Limb; 0] = [];
      assert_eq!(div_rem_bits(&NONE, &NONE, 0), None);
      assert_eq!(div_rem_euclid_bits(&NONE, &NONE, 0), None);
      assert_eq!(div_floor_bits(&NONE, &NONE, 0), None);
      assert_eq!(div_ceil_bits(&NONE, &NONE, 0), None);
      assert_eq!(next_multiple_of_bits(&NONE, &NONE, 0), None);
      assert_eq!(checked_div_exact_bits(&NONE, &NONE, 0), None);
      assert!(is_multiple_of(&NONE, &NONE));
      assert_eq!(overflowing_pow_bits(&NONE, 0, 0), (NONE, true));
      assert_eq!(overflowing_pow_bits(&NONE, 5, 0), (NONE, false));
      assert_eq!(next_power_of_two_bits(&NONE, 0), (NONE, true));
      assert_eq!((isqrt(&NONE), nth_root(&NONE, 3)), (NONE, NONE));
      assert_eq!(
        (midpoint(&NONE, &NONE), abs_diff(&NONE, &NONE)),
        (NONE, NONE)
      );
      assert_eq!(gcd(&NONE, &NONE), NONE);
      assert_eq!(checked_lcm_bits(&NONE, &NONE, 0), Some(NONE));
      assert_eq!(checked_ilog2(&NONE), None);
      assert_eq!(checked_ilog10(&NONE), None);
      assert_eq!(checked_ilog(&NONE, &NONE), None);
    }

    /// The divisors at which the division by a chunk is checked: the smallest, the bytes, the
    /// limits of 32 bits, the largest power of ten in a `u64`, and the largest.
    const CHUNK_DIVISORS: [u64; 11] = [
      1,
      2,
      3,
      10,
      255,
      256,
      (1 << 32) - 1,
      1 << 32,
      (1 << 32) + 1,
      10_000_000_000_000_000_000,
      u64::MAX,
    ];

    /// Checks `div_rem_chunk` at the patterns of `bigint::bit_patterns_of` and each divisor
    /// of [`CHUNK_DIVISORS`]: the remainder is below the divisor, the quotient times the divisor
    /// plus the remainder, through `mul_add_chunk`, is the value, and up to 128 bits both are those
    /// of `u128`.
    fn chunk_division<const N: usize>() {
      for pattern in bigint::bit_patterns_of::<Limb, N>(&widths::<N>()) {
        for divisor in CHUNK_DIVISORS {
          let (quotient, remainder) = div_rem_chunk(&pattern, divisor);
          let what = format!("{pattern:?} by {divisor}");
          assert!(remainder < divisor, "{what}");
          assert_eq!(
            mul_add_chunk(&quotient, divisor, remainder),
            (pattern, 0),
            "{what}"
          );
          if B as usize * N <= 128 {
            let value = u128::try_from(bigint::from_limbs(&pattern, false)).expect("128 bits");
            let quotient = u128::try_from(bigint::from_limbs(&quotient, false)).expect("128 bits");
            let divisor = u128::from(divisor);
            assert_eq!(
              (quotient, u128::from(remainder)),
              (value / divisor, value % divisor),
              "{what}"
            );
          }
        }
      }
    }

    /// The division by a chunk at one to three limbs, against its inverse and `u128`; with no
    /// limbs there is nothing to divide, and the remainder is zero.
    #[test]
    fn chunk_division_inverts_the_multiplication() {
      chunk_division::<1>();
      chunk_division::<2>();
      chunk_division::<3>();
      for divisor in CHUNK_DIVISORS {
        assert_eq!(div_rem_chunk::<0>(&[], divisor), ([], 0));
      }
    }

    /// Checks `div_rem_chunk` against `num-bigint` at `N` limbs, by `2^k - 1`, `2^k` and `2^k + 1`
    /// for each `k` from 1 to 63, `u64::MAX` and two seeded draws of each bit length, or under Miri
    /// every 7th of them: values of `MAX`, each limb boundary, each run of all-ones limbs from the
    /// lowest, and seeded draws.
    fn chunk_division_by_every_bit_length<const N: usize>() {
      let mut rng = Rng(0xc4c4_d1f5 ^ N as u64);
      let mut divisors = vec![u64::MAX];
      for k in 1..64 {
        divisors.extend([(1 << k) - 1, 1 << k, (1 << k) + 1]);
      }
      for bits in 1..=64u32 {
        for _ in 0..2 {
          divisors.push((rng.next() >> (64 - bits)) | (1 << (bits - 1)));
        }
      }
      let divisors = bigint::thin_by(divisors, 7, |_| false);
      let mut values = vec![[Limb::MAX; N]];
      for k in 0..N {
        values.extend([boundary::<N>(k), ones_below::<N>(k + 1)]);
      }
      values.extend((0..4).map(|_| rng.limbs::<N>()));
      for value in &values {
        let big_value = bigint::from_limbs(value, false);
        for &divisor in &divisors {
          let big_divisor = BigInt::from(divisor);
          let (quotient, remainder) = div_rem_chunk(value, divisor);
          assert_eq!(
            (bigint::from_limbs(&quotient, false), BigInt::from(remainder)),
            (&big_value / &big_divisor, &big_value % &big_divisor),
            "{value:x?} / {divisor:#x}"
          );
        }
      }
    }

    /// With `N` from 1 to 8, each narrow limb has a partial top word at some `N`, as `[u8; 3]`,
    /// `[u16; 5]` and `[u32; 7]` do, and a limb of 128 bits holds two words.
    #[test]
    fn chunk_division_by_every_bit_length_for_every_width() {
      chunk_division_by_every_bit_length::<1>();
      chunk_division_by_every_bit_length::<2>();
      chunk_division_by_every_bit_length::<3>();
      chunk_division_by_every_bit_length::<4>();
      chunk_division_by_every_bit_length::<5>();
      chunk_division_by_every_bit_length::<6>();
      chunk_division_by_every_bit_length::<7>();
      chunk_division_by_every_bit_length::<8>();
    }

    /// `div_rem_chunk` from the top significant word, in a storage of 32 limbs, which holds four
    /// words of the narrowest limb: values of exactly one, two and three significant words, each a
    /// seeded draw and the top one not zero, by each divisor of [`CHUNK_DIVISORS`] against
    /// `num-bigint`, and a value of one word against `u64` as well. For limbs of 128 bits, a value
    /// of one or of three words has nothing in the high word of its top limb.
    #[test]
    fn chunk_division_from_the_top_word() {
      let mut rng = Rng(0x7095_d1f5);
      let count = if cfg!(miri) { 2 } else { 20 };
      for words in 1..=3 {
        for _ in 0..count {
          let mut digits: Vec<u64> = (0..words).map(|_| rng.next()).collect();
          digits[words - 1] = digits[words - 1].max(1);
          let big_value = bigint::from_limbs(&digits, false);
          let value = bigint::to_limbs_of::<Limb, 32>(&big_value, false).expect("fits");
          for divisor in CHUNK_DIVISORS {
            let big_divisor = BigInt::from(divisor);
            let (quotient, remainder) = div_rem_chunk(&value, divisor);
            assert_eq!(
              (bigint::from_limbs(&quotient, false), BigInt::from(remainder)),
              (&big_value / &big_divisor, &big_value % &big_divisor),
              "{big_value:#x} / {divisor}"
            );
            if words == 1 {
              let expected = BigInt::from(digits[0] / divisor);
              assert_eq!(
                (quotient, remainder),
                (
                  bigint::to_limbs_of::<Limb, 32>(&expected, false).expect("fits"),
                  digits[0] % divisor
                ),
                "{big_value:#x} / {divisor}"
              );
            }
          }
        }
      }
    }

    /// A zero divisor fails as native division does, before any reciprocal.
    #[test]
    #[should_panic(expected = "attempt to divide by zero")]
    fn chunk_division_by_zero_panics() {
      let _ = div_rem_chunk(&[1, 2, 3], 0);
    }

    /// The inverse of an odd limb, by its definition: its product with the limb is one modulo
    /// `2^B`, for every odd limb of up to 16 bits, and for wider limbs at 1, 3, `MAX`, `MAX - 2`,
    /// `HIGH + 1` and seeded odd draws.
    #[test]
    fn odd_limbs_have_inverses() {
      let check = |d: Limb| assert_eq!(inverse_of_odd_limb(d).wrapping_mul(d), 1, "{d:#x}");
      if B <= 16 {
        for d in (1..=Limb::MAX).step_by(2) {
          check(d);
        }
      } else {
        for d in [1, 3, Limb::MAX, Limb::MAX - 2, HIGH + 1] {
          check(d);
        }
        let mut rng = Rng(0x1b7e_0dd5);
        let count = if cfg!(miri) { 100 } else { 10_000 };
        for _ in 0..count {
          check(rng.limb() | 1);
        }
      }
    }

    /// Checks `exact_quotient` and `exact_quotient_bits` against `num-bigint` at `N` limbs, on
    /// dividends built as the product of a quotient `q` and a divisor `d`, so that `q` is the exact
    /// quotient. The divisors are 1, 3, `HIGH`, `2^(B * k)`, one more than it and
    /// `2^(B * (k + 1)) - 1` for each `k` below `N`, all ones among them, and seeded draws, each
    /// also shifted left by a seeded amount where it keeps a one, which gives trailing zero bits
    /// and zero limbs; for each divisor the quotients are 0, 1, the largest whose product fits `N`
    /// limbs, and draws below it. At each width that holds the product and the divisor,
    /// `exact_quotient_bits` gives `q` as well. Draws at every pair of significant lengths of the
    /// quotient and the divisor reach the lengths between one limb and the largest. A dividend that
    /// the divisor does not divide gives a value of the width, and a zero divisor gives zero.
    fn exact_quotients<const N: usize>() {
      let mut rng = Rng(0x2c1b_3a6f ^ N as u64);
      let count = if cfg!(miri) { 2 } else { 20 };
      let max = bigint::max(B * N as u32, false);
      let modulus = &max + 1u8;
      let big = |value: &[Limb; N]| bigint::from_limbs(value, false);
      let limbs = |value: &BigInt| bigint::to_limbs_of::<Limb, N>(value, false).expect("fits");
      let fits = |value: &BigInt, bits: u32| value.bits() <= u64::from(bits);
      let low = |limb: Limb| {
        let mut value = [0; N];
        value[0] = limb;
        value
      };
      let mut divisors = vec![low(1), low(3), low(HIGH)];
      for k in 0..N {
        let power = boundary::<N>(k);
        divisors.extend([power, limbs(&(big(&power) + 1u8)), ones_below::<N>(k + 1)]);
      }
      divisors.extend((0..count).map(|_| rng.limbs::<N>()));
      let shifted: Vec<[Limb; N]> = divisors
        .iter()
        .map(|d| limbs(&((big(d) << (rng.next() % u64::from(B * N as u32))) % &modulus)))
        .filter(|d| *d != [0; N])
        .collect();
      divisors.extend(shifted);
      let widths = widths::<N>();
      for d in &divisors {
        let divisor = big(d);
        let largest = &max / &divisor;
        let mut quotients = vec![BigInt::ZERO, BigInt::from(1u8), largest.clone()];
        quotients.extend((0..2).map(|_| big(&rng.limbs::<N>()) % &largest));
        for q in &quotients {
          let product = q * &divisor;
          let x = limbs(&product);
          assert_eq!(big(&exact_quotient(&x, d)), *q, "{product} / {divisor}");
          for &bits in &widths {
            if fits(&product, bits) && fits(&divisor, bits) {
              assert_eq!(
                big(&exact_quotient_bits(&x, d, bits)),
                *q,
                "{product} / {divisor} in {bits} bits"
              );
            }
          }
        }
        // One more than a multiple of a divisor above 1 and one less than the next are no
        // multiples, and the draws may be.
        if divisor > BigInt::from(1u8) {
          let mut dividends: Vec<BigInt> = Vec::new();
          for q in &quotients {
            let product = q * &divisor;
            dividends.extend([&product + 1u8, product + &divisor - 1u8]);
          }
          dividends.retain(|x| *x <= max);
          dividends.extend((0..count).map(|_| big(&rng.limbs::<N>())));
          for x in &dividends {
            let dividend = limbs(x);
            for &bits in &widths {
              if fits(x, bits) && fits(&divisor, bits) {
                let quotient = exact_quotient_bits(&dividend, d, bits);
                assert!(fits_bits(&quotient, bits), "{x} / {divisor} in {bits} bits");
              }
            }
          }
        }
        assert_eq!(exact_quotient(d, &[0; N]), [0; N], "{divisor} / 0");
      }
      assert_eq!(exact_quotient(&[0; N], &[0; N]), [0; N]);
      let draws = if cfg!(miri) { 1 } else { 4 };
      for dn in 1..=N {
        for qn in 1..=N - dn {
          for _ in 0..draws {
            let (d, q) = (rng.significant::<N>(dn), rng.significant::<N>(qn));
            let x = limbs(&(big(&q) * big(&d)));
            assert_eq!(exact_quotient(&x, &d), q, "{q:x?} * {d:x?}");
          }
        }
      }
    }

    /// `exact_quotient` against `num-bigint` at one limb to eight; with no limbs there is nothing
    /// to divide, and the quotient is no limbs.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn exact_quotient_inverts_the_multiplication() {
      exact_quotients::<1>();
      exact_quotients::<2>();
      exact_quotients::<3>();
      exact_quotients::<4>();
      exact_quotients::<5>();
      exact_quotients::<6>();
      exact_quotients::<7>();
      exact_quotients::<8>();
      assert!(exact_quotient::<0>(&[], &[]).is_empty());
      assert!(exact_quotient_bits::<0>(&[], &[], 0).is_empty());
    }

    /// `(2 * 2^B - 1) * (2^(3B) - 1)` by `2^(3B) - 1`, which is `[1, MAX - 1, MAX, MAX - 1, 1]` by
    /// `[MAX, MAX, MAX]`: the first quotient limb is `MAX`, and at the third limb of the divisor
    /// the product `MAX * MAX + MAX` has the high limb `MAX` and the low limb zero, the one state
    /// in which the carry of the subtraction takes a high limb of `MAX`, which no draw is sure to
    /// reach.
    #[test]
    fn exact_quotient_takes_the_largest_carry() {
      fn check<const N: usize>() {
        const MAX: Limb = Limb::MAX;
        let mut dividend = [0; N];
        dividend[..5].copy_from_slice(&[1, MAX - 1, MAX, MAX - 1, 1]);
        let divisor = ones_below::<N>(3);
        let mut quotient = [0; N];
        quotient[..2].copy_from_slice(&[MAX, 1]);
        assert_eq!(
          bigint::from_limbs(&quotient, false) * bigint::from_limbs(&divisor, false),
          bigint::from_limbs(&dividend, false)
        );
        assert_eq!(exact_quotient(&dividend, &divisor), quotient);
      }
      check::<5>();
      check::<8>();
    }

    /// `exact_divide_halves` at each set of [`LOWERED`] on exact dividends built as `q * d` modulo
    /// `2^(B * n)`, quotients of 1 to 60 limbs and divisors of 1 to `n` limbs with the low bit set
    /// (every 7th length under Miri), in a slice of exactly `exact_divide_need` limbs in all ones
    /// and in zeros, leaving equal slices, against `q`.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn exact_divisions_in_place() {
      let mut rng = Rng(0xe4a7_d1f1);
      for t in LOWERED {
        for n in 1usize..=60 {
          if cfg!(miri) && !(n - 1).is_multiple_of(7) {
            continue;
          }
          let byte_len = n * LIMB_BYTES;
          for draw in 0..4 {
            let m = match draw {
              0 => 1,
              1 => (n / 2).max(1),
              2 => n,
              _ => (rng.next() as usize % n) + 1,
            };
            let q: Vec<Limb> = (0..n).map(|_| rng.limb()).collect();
            let mut d: Vec<Limb> = (0..m).map(|_| rng.limb()).collect();
            d[0] |= 1;
            let product = bigint::from_limbs(&q, false) * bigint::from_limbs(&d, false);
            let (_, mut bytes) = product.to_bytes_le();
            bytes.resize(byte_len, 0);
            let dividend: Vec<Limb> = bytes
              .chunks_exact(LIMB_BYTES)
              .map(|chunk| Limb::from_le_bytes(chunk.try_into().expect("limb bytes")))
              .collect();
            let inverse = inverse_of_odd_limb(d[0]);
            let need = exact_divide_need(n, m, t);
            let mut ones = vec![Limb::MAX; need];
            let mut zeros = vec![0; need];
            for scratch in [&mut ones, &mut zeros] {
              let mut np = dividend.clone();
              exact_divide_halves(&mut np, &d, inverse, scratch, t);
              assert_eq!(np, q, "n={n}, m={m}");
            }
            assert_eq!(ones, zeros, "n={n}, m={m}");
          }
        }
      }
    }

    /// `exact_quotient_in` through each of its three divisor arms (one limb, whole-limb shift, and
    /// bit shift) at each set of [`LOWERED`] in a storage of 40 limbs, in a slice of exactly
    /// `exact_quotient_need` limbs in all ones and in zeros, leaving equal slices, against
    /// `num-bigint`.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn exact_quotient_in_exactly_its_working_space() {
      let mut rng = Rng(0x40e4_a7d1);
      let to_limbs = |value: &BigInt| bigint::to_limbs_of::<Limb, 40>(value, false).expect("fits");
      let step = if cfg!(miri) { 9 } else { 3 };
      for t in LOWERED {
        for q_len in (t.hensel_halves..=34).step_by(step) {
          let arms = [
            (1, if q_len.is_multiple_of(2) { 3 } else { B }),
            ((39 - q_len).min(q_len), B),
            ((38 - q_len).min(q_len), B + 5),
          ];
          for (dn, shift) in arms {
            let mut q = rng.significant::<40>(q_len);
            q[q_len - 1] |= 1;
            let mut d = rng.significant::<40>(dn);
            d[0] |= 1;
            let big_q = bigint::from_limbs(&q, false);
            let big_d = bigint::from_limbs(&d, false) << shift;
            let lhs = to_limbs(&(&big_q * &big_d));
            let rhs = to_limbs(&big_d);
            let qn = shifted_limbs(&lhs, shift) - shifted_limbs(&rhs, shift) + 1;
            let dl = smaller(shifted_limbs(&rhs, shift), qn);
            let need = exact_quotient_need(qn, dl, !shift.is_multiple_of(B), t);
            let mut ones = vec![Limb::MAX; need];
            let mut zeros = vec![0; need];
            for work in [&mut ones, &mut zeros] {
              let got = exact_quotient_in(&lhs, &rhs, shift, qn, dl, work, t);
              assert_eq!(got, q, "qn={qn}, dl={dl}, shift={shift}");
            }
            assert_eq!(ones, zeros, "qn={qn}, dl={dl}, shift={shift}");
          }
        }
      }
    }

    /// Checks `exact_quotient` in a storage of `N` limbs across `THRESHOLDS.hensel_halves` against
    /// `num-bigint`. Holds its `N`-limb arrays in this frame alone.
    #[inline(never)]
    fn check_exact_quotient_at<const N: usize>() {
      let mut rng = Rng(0xe4a7_0000 ^ N as u64);
      let max = bigint::max(B * N as u32, false);
      let to_limbs = |value: &BigInt| bigint::to_limbs_of::<Limb, N>(value, false).expect("fits");
      let hh = THRESHOLDS.hensel_halves;
      let mut check = |q_len: usize, dn: usize, shift: u32| {
        let mut d_vec: Vec<Limb> = (0..dn).map(|_| rng.limb()).collect();
        d_vec[0] |= 1;
        d_vec[dn - 1] |= 1;
        let big_d = bigint::from_limbs(&d_vec, false) << shift;
        let q = rng.significant::<N>(q_len);
        let big_q = bigint::from_limbs(&q, false);
        let lhs = to_limbs(&(&big_q * &big_d));
        let rhs = to_limbs(&big_d);
        assert_eq!(exact_quotient(&lhs, &rhs), q, "N={N}, dn={dn}, shift={shift}");
      };
      for dn in [1, 2, 7, 70] {
        if hh + dn <= N {
          check(hh, dn, 0);
          if !cfg!(miri) && N - dn > hh {
            check(N - dn, dn, 0);
          }
        }
      }
      // A one-limb odd divisor reaching `N`-limb quotients.
      let mut three = [0; N];
      three[0] = 3;
      let big_q = &max / 3u8;
      let lhs = to_limbs(&(&big_q * 3u8));
      assert_eq!(exact_quotient(&lhs, &three), to_limbs(&big_q), "N={N} / 3");
      for (dn, shift) in [(3, 5), (70, 5), (3, 2 * B), (70, 2 * B)] {
        let shift_limbs = shift.div_ceil(B) as usize;
        if hh + dn + shift_limbs <= N {
          check(hh, dn, shift);
          if !cfg!(miri) && N - dn - shift_limbs > hh {
            check(N - dn - shift_limbs, dn, shift);
          }
        }
      }
    }

    /// `exact_quotient` in storages of 200 and 256 limbs across the real threshold (180 limbs, 90
    /// for 128-bit limbs) for odd, bit-shifted and whole-limb-shifted divisors, against
    /// `num-bigint`.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn exact_quotient_at_the_real_thresholds() {
      check_exact_quotient_at::<200>();
      check_exact_quotient_at::<256>();
    }

    /// The working space of `exact_quotient` holds every need of its width, with no division
    /// computed: for each storage of up to 1024 limbs (64 under Miri), `exact_quotient_need` over
    /// `qn + dl <= n + 1`, `1 <= dl <= qn` at a stride of 7 and its ends stays within
    /// `exact_quotient_bound`, and that within `exact_quotient_arrays(n) * n`, and likewise beyond
    /// at a stride of 37 to 8192.
    #[test]
    fn exact_quotient_within_its_bound() {
      assert_eq!(exact_quotient_bound(0, THRESHOLDS), 0);
      let widest = if cfg!(miri) { 64 } else { 1024 };
      let mut largest: usize = 0;
      for n in 0..=widest {
        for qn in 1..=n {
          let max_dl = qn.min(n + 1 - qn);
          for dl in (1..=max_dl).step_by(7) {
            largest = largest.max(exact_quotient_need(qn, dl, true, THRESHOLDS));
          }
          largest = largest.max(exact_quotient_need(qn, max_dl, true, THRESHOLDS));
        }
        let bound = exact_quotient_bound(n, THRESHOLDS);
        assert!(largest <= bound, "{n} limbs");
        assert!(bound <= exact_quotient_arrays(n) * n, "{n} limbs");
      }
      for n in (1024..=8192).step_by(37) {
        let bound = exact_quotient_bound(n, THRESHOLDS);
        for (qn, dl) in [(n, 1), (n - 1, 2), (n - n / 4, n / 4), (n / 2 + 1, n / 2)] {
          assert!(
            exact_quotient_need(qn, dl, true, THRESHOLDS) <= bound,
            "{n} limbs: qn={qn}, dl={dl}"
          );
        }
        assert!(bound <= exact_quotient_arrays(n) * n, "{n} limbs");
      }
    }

    /// Checks `checked_read_digits` at each width of `widths::<N>()` against the model, at every
    /// sequence of the digits 0, 1, `radix - 1`, `radix` and 255 in the radixes 2 and 10, and 0, 1
    /// and 255 in the radix 256, of up to `bigint::digit_sequence_len()` digits, in both orders.
    fn digits_against_the_model<const N: usize>() {
      for radix in [2u32, 10, 256] {
        let set: Vec<u8> = if radix == 256 {
          vec![0, 1, 255]
        } else {
          vec![0, 1, radix as u8 - 1, radix as u8, 255]
        };
        for digits in bigint::digit_sequences(&set, bigint::digit_sequence_len()) {
          for big_endian in [false, true] {
            for width in widths::<N>() {
              let expected = bigint::digits_value(&digits, big_endian, radix.into())
                .filter(|value| value.bits() <= u64::from(width));
              assert_eq!(
                checked_read_digits::<N>(&digits, big_endian, radix, width)
                  .map(|value| bigint::from_limbs(&value, false)),
                expected,
                "{digits:?} in radix {radix}, big-endian {big_endian}, at {width} bits"
              );
            }
          }
        }
      }
    }

    /// The reader of digits at no limbs to three, against the model: `None` for a digit outside
    /// the radix and for a value outside the width, and zeros above the value are read.
    #[test]
    fn digits_read_as_the_model() {
      digits_against_the_model::<0>();
      digits_against_the_model::<1>();
      digits_against_the_model::<2>();
      digits_against_the_model::<3>();
    }

    limb_layer_tests!(@bits false, cast_signed_bits);

    /// Checks `saturating_cast_signed_bits` at each width of `widths::<N>()` and each pattern of
    /// `bigint::bit_patterns_of` cut to the width, against the steps that it replaces, the cast of
    /// the value or, with its top bit set, of the complement of that bit, and against the bit
    /// model: the pattern read in two's complement, or every bit below the top one.
    fn saturating_cast_against_its_steps<const N: usize>() {
      let widths = widths::<N>();
      for pattern in bigint::bit_patterns_of::<Limb, N>(&widths) {
        for &width in &widths {
          let p = bigint::pattern_of_limbs(&pattern, width);
          let x = bigint::limbs_of_pattern::<Limb, N>(&p, false);
          let steps = if bit(&x, width.wrapping_sub(1), width) {
            cast_signed_bits(&not_bits(&isolate_highest_one_bits(&x, width), width), width)
          } else {
            cast_signed_bits(&x, width)
          };
          let saturated = if model::sign(&p) {
            model::pattern(width, |i| i + 1 < width)
          } else {
            p.clone()
          };
          assert_eq!(
            [saturating_cast_signed_bits(&x, width), steps],
            [bigint::limbs_of_pattern::<Limb, N>(&saturated, true); 2],
            "{}",
            model::text(&p)
          );
        }
      }
    }

    /// `saturating_cast_signed_bits` against the steps that it replaces and the bit model, at the
    /// widths of the bit operations, zero bits and one bit among them, at no limbs to three.
    #[test]
    fn saturating_cast_signed_matches_its_steps() {
      saturating_cast_against_its_steps::<0>();
      saturating_cast_against_its_steps::<1>();
      saturating_cast_against_its_steps::<2>();
      saturating_cast_against_its_steps::<3>();
    }

    /// The decimal digits of `value`, as the integer core writes them.
    fn decimal_text<const N: usize>(value: &[Limb; N]) -> Vec<u8> {
      let mut buf = vec![0; DIGITS_PER_LIMB * N.max(1)];
      let start = write_digits_into(value, &mut buf);
      buf[start..].to_vec()
    }

    /// The decimal texts at the limit of `bits` bits, from 1 to `B * N`, with what they parse to:
    /// the largest value, and past it ten times that value and, below `B * N` bits, one more than
    /// that value, which overflow.
    fn boundary_texts<const N: usize>(
      bits: u32,
    ) -> Vec<(Vec<u8>, Result<[Limb; N], IntErrorKind>)> {
      let max = max_of_bits::<N>(bits);
      let text = decimal_text(&max);
      let mut texts = vec![
        (text.clone(), Ok(max)),
        ([&text[..], b"0"].concat(), Err(IntErrorKind::PosOverflow)),
      ];
      if bits < B * N as u32 {
        texts.push((decimal_text(&pow2::<N>(bits)), Err(IntErrorKind::PosOverflow)));
      }
      texts
    }

    limb_layer_tests!(@text false);

    limb_layer_tests!(@bytes false);

    limb_layer_tests!(@words false, UintCore);

    limb_layer_tests!(@limbs false);

    limb_layer_tests!(@compare false);

    limb_layer_tests!(@float false);

    /// A shift whose whole-limb offset does not fit in 16 bits leaves nothing of a value, as the
    /// offsets `1 << 16` and one more, `u32::MAX` and `B * N` do.
    #[test]
    fn shifts_by_offsets_wider_than_16_bits_clear_the_value() {
      fn check<const N: usize>() {
        let width = B * N as u32;
        for shift in [B << 16, (B << 16) + 1, u32::MAX, width] {
          assert_eq!(shift_left(&[1; N], shift), [0; N], "<< {shift}");
          assert_eq!(shift_right(&[Limb::MAX; N], shift), [0; N], ">> {shift}");
        }
      }
      check::<1>();
      check::<3>();
    }

    /// Checks the count of ones and the shifts of whole limbs on `p`, a pattern of `B * N` bits,
    /// against the bit model, at each amount of `shifts`.
    fn check_whole_limbs<const N: usize>(p: &[bool], shifts: &[u32]) {
      let limbs = |pattern: &[bool]| bigint::limbs_of_pattern::<Limb, N>(pattern, false);
      let x = limbs(p);
      assert_eq!(count_ones(&x), model::count_ones(p), "{}", model::text(p));
      for &shift in shifts {
        assert_eq!(
          shift_left(&x, shift),
          limbs(&model::shl(p, shift)),
          "{} << {shift}",
          model::text(p)
        );
        assert_eq!(
          shift_right(&x, shift),
          limbs(&model::shr(p, shift, false)),
          "{} >> {shift}",
          model::text(p)
        );
      }
    }

    /// Greatest common divisor of two non-negative `BigInt`s via `num-integer` on `BigUint`.
    fn big_gcd(a: &BigInt, b: &BigInt) -> BigInt {
      use num_integer::Integer;
      BigInt::from(a.magnitude().gcd(b.magnitude()))
    }

    /// Least common multiple of two non-negative `BigInt`s via `num-integer` on `BigUint`.
    fn big_lcm(a: &BigInt, b: &BigInt) -> BigInt {
      use num_integer::Integer;
      BigInt::from(a.magnitude().lcm(b.magnitude()))
    }

    /// Extended greatest common divisor of two `BigInt`s via `num-integer` on `BigInt`, except at
    /// `(0, 0)` where `num-integer` returns `(0, 1, 0)` and this crate returns `(0, 0, 0)`.
    fn big_extended_gcd(a: &BigInt, b: &BigInt) -> (BigInt, BigInt, BigInt) {
      use num_integer::Integer;
      let zero = BigInt::ZERO;
      if *a == zero && *b == zero {
        return (zero.clone(), zero.clone(), zero);
      }
      let bezout = a.extended_gcd(b);
      assert_eq!(a * &bezout.x + b * &bezout.y, bezout.gcd);
      (bezout.gcd, bezout.x, bezout.y)
    }

    /// Lowered thresholds for multi-step `gcd_in`, `checked_lcm_bits_in` and `extended_gcd_in`
    /// working-space checks: Karatsuba, Mulders' low product, Burnikel-Ziegler division by halves
    /// and Hensel's division by halves all run from 4 limbs while Toom-3 and Toom-4 stay at their
    /// valid minimums.
    const LOWERED_GCD: Thresholds = Thresholds {
      karatsuba: 4,
      square_karatsuba: 4,
      low_product: 4,
      toom4: 64,
      square_toom4: 64,
      toom3: 32,
      square_toom3: 32,
      division_halves: 4,
      hensel_halves: 4,
      whole_inverse: 4,
      gcd_long: usize::MAX,
      gcdext_long: usize::MAX,
      hgcd: usize::MAX,
      matrix_strassen: usize::MAX,
    };

    /// Checks `gcd_need`, `checked_lcm_need` and `extended_gcd_need` against their closed-form
    /// bounds and shell array counts up to 1024 limbs (64 under Miri) and at a stride to 8192
    /// limbs.
    #[test]
    fn gcd_and_lcm_within_their_bound() {
      assert_eq!(gcd_bound(0, THRESHOLDS), 0);
      assert_eq!(checked_lcm_bound(0, THRESHOLDS), 0);
      assert_eq!(extended_gcd_bound(0, THRESHOLDS), 0);
      let empty: [Limb; 0] = [];
      assert_eq!(gcd::<0>(&empty, &empty), empty);
      assert_eq!(checked_lcm_bits::<0>(&empty, &empty, 0), Some(empty));
      assert_eq!(extended_gcd::<0>(&empty, &empty), (empty, empty, empty));
      let widest = if cfg!(miri) { 64 } else { 1024 };
      for n in 0..=widest {
        let g_bound = gcd_bound(n, THRESHOLDS);
        let l_bound = checked_lcm_bound(n, THRESHOLDS);
        let e_bound = extended_gcd_bound(n, THRESHOLDS);
        assert!(g_bound <= gcd_arrays(n).saturating_mul(n), "{n} limbs");
        assert!(l_bound <= checked_lcm_arrays(n).saturating_mul(n), "{n} limbs");
        assert!(e_bound <= extended_gcd_arrays(n).saturating_mul(n), "{n} limbs");
        if (B as usize) * n > 128 {
          for lb in [1, n / 2 + 1, n] {
            assert!(gcd_need(n, lb, THRESHOLDS) <= g_bound, "{n} and {lb}");
            assert!(
              checked_lcm_need(n, lb, n, THRESHOLDS) <= l_bound,
              "{n} and {lb}"
            );
            assert!(
              extended_gcd_need(n, lb, THRESHOLDS) <= e_bound,
              "{n} and {lb}"
            );
          }
        }
      }
      if !cfg!(miri) {
        let mut wide_ns: Vec<usize> = (1024..=8192).step_by(37).collect();
        wide_ns.extend([282, 283, 328, 329, 565, 566, 657, 658, 1024, 2048, 8192]);
        wide_ns.sort_unstable();
        wide_ns.dedup();
        for n in wide_ns {
          let g_bound = gcd_bound(n, THRESHOLDS);
          let l_bound = checked_lcm_bound(n, THRESHOLDS);
          let e_bound = extended_gcd_bound(n, THRESHOLDS);
          assert!(g_bound <= gcd_arrays(n).saturating_mul(n), "{n} limbs");
          assert!(l_bound <= checked_lcm_arrays(n).saturating_mul(n), "{n} limbs");
          assert!(e_bound <= extended_gcd_arrays(n).saturating_mul(n), "{n} limbs");
          assert!(gcd_need(n, n, THRESHOLDS) <= g_bound, "{n} limbs");
          assert!(
            checked_lcm_need(n, n, n, THRESHOLDS) <= l_bound,
            "{n} limbs"
          );
          assert!(
            checked_lcm_need(n / 2 + 1, n - n / 2, n, THRESHOLDS) <= l_bound,
            "{n} limbs"
          );
          assert!(extended_gcd_need(n, n, THRESHOLDS) <= e_bound, "{n} limbs");
          assert!(
            extended_gcd_need(n, n / 2 + 1, THRESHOLDS) <= e_bound,
            "{n} limbs"
          );
        }
      }
    }

    /// Checks `simulate` directly against Euclidean steps on 128-bit values: determinant `+-1`,
    /// zero steps when a quotient exceeds 64 bits or on inexact equal inputs, and exact step
    /// equivalence on Fibonacci prefixes and random pairs.
    #[test]
    fn simulate_matches_euclid() {
      let mut f0: u128 = 1;
      let mut f1: u128 = 2;
      while let Some(next) = f0.checked_add(f1) {
        f0 = f1;
        f1 = next;
      }
      let m_fib = simulate(f1, f0, false);
      assert!(m_fib.steps > 50);
      let det = BigInt::from(m_fib.u1) * BigInt::from(m_fib.v2)
        - BigInt::from(m_fib.u2) * BigInt::from(m_fib.v1);
      assert_eq!(
        det,
        BigInt::from(if m_fib.steps.is_multiple_of(2) { 1i8 } else { -1i8 })
      );

      // Equal values: Collins' stopping condition rejects `r = 0` in inexact mode, while exact
      // mode takes one step to `(v, 0)` without swapping first.
      assert_eq!(simulate(1 << 127, 1 << 127, false).steps, 0);
      let exact_eq = simulate(99, 99, true);
      assert_eq!(
        (exact_eq.steps, exact_eq.u1, exact_eq.v1, exact_eq.u2, exact_eq.v2),
        (1, 0, 1, 1, 1)
      );

      // A quotient exceeding 64 bits cannot fit `u64` cofactors and returns 0 steps in both modes.
      assert_eq!(simulate(1u128 << 120, 3, false).steps, 0);
      assert_eq!(simulate(1u128 << 120, 3, true).steps, 0);

      let mut rng = Rng(0x51a0_1a7e);
      let draws = if cfg!(miri) { 16 } else { 256 };
      for _ in 0..draws {
        let mut a = ((rng.next() as u128) << 64) | (rng.next() as u128) | (1u128 << 127);
        let mut b = ((rng.next() as u128) << 64) | (rng.next() as u128);
        if b == 0 {
          b = 1;
        }
        if a < b {
          (a, b) = (b, a);
        }
        let m = simulate(a, b, false);
        let (mut ea, mut eb) = (a, b);
        for _ in 0..m.steps {
          (ea, eb) = (eb, ea % eb);
        }
        let (big_a, big_b) = (BigInt::from(a), BigInt::from(b));
        let (ca, cb) = if m.steps.is_multiple_of(2) {
          (
            BigInt::from(m.u1) * &big_a - BigInt::from(m.v1) * &big_b,
            BigInt::from(m.v2) * &big_b - BigInt::from(m.u2) * &big_a,
          )
        } else {
          (
            BigInt::from(m.v1) * &big_b - BigInt::from(m.u1) * &big_a,
            BigInt::from(m.u2) * &big_a - BigInt::from(m.v2) * &big_b,
          )
        };
        assert_eq!((ca, cb), (BigInt::from(ea), BigInt::from(eb)));
      }
    }

    /// Runs `gcd_in` and `checked_lcm_bits_in` in 20 limbs (at least 160 bits for every limb
    /// type, above the 128-bit `u8` window of 17 limbs) on slices of exact `*_need` length filled
    /// with all ones and with zeros, at `LOWERED_GCD` and `THRESHOLDS`.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn gcd_and_lcm_in_exactly_their_working_space() {
      let mut rng = Rng(0x4810_2020);
      let full_bits = B * 20;
      let max = bigint::max(full_bits, false);
      let step = if cfg!(miri) { 5 } else { 2 };
      for t in [LOWERED_GCD, THRESHOLDS] {
        // Equal values of every sampled length, exercising tie preservation.
        for len in (1..=20).step_by(step) {
          let x = rng.significant::<20>(len);
          let need_g = gcd_need(len, len, t);
          for mut work in [vec![Limb::MAX; need_g], vec![0; need_g]] {
            assert_eq!(gcd_in(&x, &x, len, len, &mut work, t), x, "equal len={len}");
          }
          let need_l = checked_lcm_need(len, len, 20, t);
          for mut work in [vec![Limb::MAX; need_l], vec![0; need_l]] {
            assert_eq!(
              checked_lcm_bits_in(&x, &x, len, len, full_bits, &mut work, t),
              Some(x),
              "equal lcm len={len}"
            );
          }
          let need_e = extended_gcd_need(len, len, t);
          for mut work in [vec![Limb::MAX; need_e], vec![0; need_e]] {
            assert_eq!(
              extended_gcd_in(&x, &x, len, len, &mut work, t),
              (x, [0; 20], one::<20>()),
              "equal extended_gcd len={len}"
            );
          }
        }
        for la in (1..=20).step_by(step) {
          for lb in (1..=20).step_by(step) {
            let mut lhs = rng.significant::<20>(la);
            let mut rhs = rng.significant::<20>(lb);
            // Cycle parity combinations across `(la, lb)` so both cosequence tracking branches
            // (even `lhs` with odd `rhs`, odd `lhs` with even `rhs`, and both odd) run.
            match (la + lb) % 3 {
              0 => {
                lhs[0] &= !1;
                if la == 1 && lhs[0] == 0 {
                  lhs[0] = 2;
                }
                rhs[0] |= 1;
              }
              1 => {
                lhs[0] |= 1;
                rhs[0] &= !1;
                if lb == 1 && rhs[0] == 0 {
                  rhs[0] = 2;
                }
              }
              _ => {
                lhs[0] |= 1;
                rhs[0] |= 1;
              }
            }
            let (la_cur, lb_cur) = (significant_limbs(&lhs), significant_limbs(&rhs));
            assert_eq!((la_cur, lb_cur), (la, lb));
            let (big_a, big_b) = (
              bigint::from_limbs(&lhs, false),
              bigint::from_limbs(&rhs, false),
            );
            let expected_g = big_gcd(&big_a, &big_b);
            let need_g = gcd_need(la_cur, lb_cur, t);
            for mut work in [vec![Limb::MAX; need_g], vec![0; need_g]] {
              let got = gcd_in(&lhs, &rhs, la_cur, lb_cur, &mut work, t);
              assert_eq!(
                bigint::from_limbs(&got, false),
                expected_g,
                "gcd {la} and {lb}"
              );
            }
            let exact_l = big_lcm(&big_a, &big_b);
            let expected_l = (exact_l <= max).then_some(exact_l);
            let need_l = checked_lcm_need(la_cur, lb_cur, 20, t);
            for mut work in [vec![Limb::MAX; need_l], vec![0; need_l]] {
              let got = checked_lcm_bits_in(&lhs, &rhs, la_cur, lb_cur, full_bits, &mut work, t);
              assert_eq!(
                got.map(|v| bigint::from_limbs(&v, false)),
                expected_l,
                "lcm {la} and {lb}"
              );
            }
            let expected_ext = big_extended_gcd(&big_a, &big_b);
            let need_e = extended_gcd_need(la_cur, lb_cur, t);
            for mut work in [vec![Limb::MAX; need_e], vec![0; need_e]] {
              let (eg, ex, ey) = extended_gcd_in(&lhs, &rhs, la_cur, lb_cur, &mut work, t);
              assert_eq!(
                (
                  bigint::from_limbs(&eg, false),
                  bigint::from_limbs(&ex, true),
                  bigint::from_limbs(&ey, true),
                ),
                expected_ext,
                "extended_gcd {la} and {lb}"
              );
            }
          }
        }
      }
    }

    /// Checks `gcd`, `checked_lcm_bits` and `extended_gcd` at 64 limbs in a dedicated frame:
    /// adjacent Fibonacci numbers, operands separated by more than 64 bits (forcing division
    /// steps), powers of two, and equal operands.
    #[inline(never)]
    fn check_gcd_and_lcm_at_64() {
      let full_bits = B * 64;
      let max = bigint::max(full_bits, false);
      let (mut f0, mut f1) = (BigInt::from(1u8), BigInt::from(2u8));
      while &f0 + &f1 <= max {
        let next = &f0 + &f1;
        f0 = f1;
        f1 = next;
      }
      let a_fib: [Limb; 64] = bigint::to_limbs_of(&f1, false).expect("fits");
      let b_fib: [Limb; 64] = bigint::to_limbs_of(&f0, false).expect("fits");
      assert_eq!(gcd(&a_fib, &b_fib), one::<64>());
      assert_eq!(checked_lcm_bits(&a_fib, &b_fib, full_bits), None);
      let (fg, fx, fy) = extended_gcd(&a_fib, &b_fib);
      assert_eq!(
        (
          bigint::from_limbs(&fg, false),
          bigint::from_limbs(&fx, true),
          bigint::from_limbs(&fy, true),
        ),
        big_extended_gcd(&f1, &f0)
      );

      // More than 64 bits apart: `2^(full_bits - 1) + 7` and `3`.
      let mut wide = boundary::<64>(63);
      wide[0] = 7;
      let mut three = [0; 64];
      three[0] = 3;
      let big_wide = bigint::from_limbs(&wide, false);
      let big_three = bigint::from_limbs(&three, false);
      let expected = big_gcd(&big_wide, &big_three);
      assert_eq!(bigint::from_limbs(&gcd(&wide, &three), false), expected);
      assert_eq!(bigint::from_limbs(&gcd(&three, &wide), false), expected);
      assert_eq!(gcd(&wide, &wide), wide);
      for (lhs, rhs, bl, br) in [
        (&wide, &three, &big_wide, &big_three),
        (&three, &wide, &big_three, &big_wide),
        (&wide, &wide, &big_wide, &big_wide),
      ] {
        let (eg, ex, ey) = extended_gcd(lhs, rhs);
        assert_eq!(
          (
            bigint::from_limbs(&eg, false),
            bigint::from_limbs(&ex, true),
            bigint::from_limbs(&ey, true),
          ),
          big_extended_gcd(bl, br)
        );
      }
    }

    /// Checks `gcd`, `checked_lcm_bits` and `extended_gcd` across narrow and wide limb counts,
    /// including 17 limbs (136 bits for `u8`, crossing 128 bits) and 64 limbs.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn gcd_and_lcm_edges_and_fibonacci() {
      fn check_edges<const N: usize>() {
        let full = B * N as u32;
        let max_arr = [Limb::MAX; N];
        let one_arr = one::<N>();
        assert_eq!(gcd(&[0; N], &[0; N]), [0; N]);
        assert_eq!(gcd(&max_arr, &[0; N]), max_arr);
        assert_eq!(gcd(&[0; N], &max_arr), max_arr);
        assert_eq!(gcd(&max_arr, &one_arr), one_arr);
        assert_eq!(gcd(&max_arr, &max_arr), max_arr);
        assert_eq!(extended_gcd(&[0; N], &[0; N]), ([0; N], [0; N], [0; N]));
        assert_eq!(extended_gcd(&max_arr, &[0; N]), (max_arr, one_arr, [0; N]));
        assert_eq!(extended_gcd(&[0; N], &max_arr), (max_arr, [0; N], one_arr));
        assert_eq!(extended_gcd(&max_arr, &max_arr), (max_arr, [0; N], one_arr));
        assert_eq!(checked_lcm_bits(&max_arr, &[0; N], full), Some([0; N]));
        assert_eq!(checked_lcm_bits(&[0; N], &max_arr, full), Some([0; N]));
        assert_eq!(checked_lcm_bits(&max_arr, &max_arr, full), Some(max_arr));
        assert_eq!(checked_lcm_bits(&max_arr, &max_arr, full - 1), None);
        if N >= 2 {
          let p1 = boundary::<N>(1);
          let p2 = boundary::<N>(N - 1);
          assert_eq!(gcd(&p1, &p2), p1);
          assert_eq!(checked_lcm_bits(&p1, &p2, full), Some(p2));
          // Even/odd cosequence tracking combinations at `N` limbs.
          let mut even_val = max_arr;
          even_val[0] &= !1;
          let big_even = bigint::from_limbs(&even_val, false);
          let big_odd = bigint::from_limbs(&max_arr, false);
          for (l, r, bl, br) in [
            (&even_val, &max_arr, &big_even, &big_odd),
            (&max_arr, &even_val, &big_odd, &big_even),
          ] {
            let (eg, ex, ey) = extended_gcd(l, r);
            assert_eq!(
              (
                bigint::from_limbs(&eg, false),
                bigint::from_limbs(&ex, true),
                bigint::from_limbs(&ey, true),
              ),
              big_extended_gcd(bl, br)
            );
          }
        }
      }
      check_edges::<1>();
      check_edges::<2>();
      check_edges::<4>();
      check_edges::<8>();
      check_edges::<17>();
      if !cfg!(miri) {
        check_gcd_and_lcm_at_64();
      }
    }

    /// Lowered half-GCD threshold sets forcing multi-level `hgcd` recursion, backed-off wide
    /// quotient steps, both `p = an / 2` and `p = an / 3` cosequence steps, Strassen's
    /// seven-product matrix product (`matrix_strassen: 2` and `3`), and the eight-product fallback
    /// (`matrix_strassen: usize::MAX`) on modest limb counts.
    const LOWERED_HGCD: [Thresholds; 3] = [
      Thresholds {
        karatsuba: 4,
        square_karatsuba: 4,
        low_product: 4,
        toom4: 64,
        square_toom4: 64,
        toom3: 32,
        square_toom3: 32,
        division_halves: 4,
        hensel_halves: 4,
        whole_inverse: 4,
        gcd_long: 8,
        gcdext_long: 7,
        hgcd: 4,
        matrix_strassen: 2,
      },
      Thresholds {
        karatsuba: 4,
        square_karatsuba: 4,
        low_product: 4,
        toom4: 64,
        square_toom4: 64,
        toom3: 32,
        square_toom3: 32,
        division_halves: 4,
        hensel_halves: 4,
        whole_inverse: 4,
        gcd_long: 9,
        gcdext_long: 8,
        hgcd: 5,
        matrix_strassen: 3,
      },
      Thresholds {
        karatsuba: 4,
        square_karatsuba: 4,
        low_product: 4,
        toom4: 64,
        square_toom4: 64,
        toom3: 32,
        square_toom3: 32,
        division_halves: 5,
        hensel_halves: 4,
        whole_inverse: 4,
        gcd_long: 12,
        gcdext_long: 10,
        hgcd: 6,
        matrix_strassen: usize::MAX,
      },
    ];

    /// Checks `gcd_in`, `checked_lcm_bits_in`, `extended_gcd_in` and `inv_mod_in` on `lhs` and
    /// `rhs` of `N` limbs under half-GCD thresholds `t` in exact-need `Limb::MAX`-filled and
    /// zero-filled working slices, asserting bit-for-bit equality with `PLAIN` (Lehmer) and with
    /// `num-bigint` / `num-integer`.
    fn assert_hgcd_pair_matches_lehmer<const N: usize>(
      lhs: &[Limb; N],
      rhs: &[Limb; N],
      t: Thresholds,
    ) {
      let (la, lb) = (significant_limbs(lhs), significant_limbs(rhs));
      assert!(la >= 1 && lb >= 1);
      let full_bits = B * N as u32;
      let max = bigint::max(full_bits, false);
      let (big_a, big_b) = (
        bigint::from_limbs(lhs, false),
        bigint::from_limbs(rhs, false),
      );

      let plain_g = {
        let need_p = gcd_need(la, lb, PLAIN);
        let mut ws = vec![0; need_p];
        gcd_in(lhs, rhs, la, lb, &mut ws, PLAIN)
      };
      assert_eq!(bigint::from_limbs(&plain_g, false), big_gcd(&big_a, &big_b));
      let need_g = gcd_need(la, lb, t);
      for fill in [Limb::MAX, 0] {
        let mut work = vec![fill; need_g];
        let got_g = gcd_in(lhs, rhs, la, lb, &mut work, t);
        assert_eq!(got_g, plain_g, "hgcd gcd mismatch on ({big_a}, {big_b})");
      }

      let exact_l = big_lcm(&big_a, &big_b);
      let expected_l = (exact_l <= max).then_some(exact_l);
      let need_l = checked_lcm_need(la, lb, N, t);
      for fill in [Limb::MAX, 0] {
        let mut work = vec![fill; need_l];
        let got_l = checked_lcm_bits_in(lhs, rhs, la, lb, full_bits, &mut work, t);
        assert_eq!(
          got_l.map(|v| bigint::from_limbs(&v, false)),
          expected_l,
          "hgcd lcm mismatch on ({big_a}, {big_b})"
        );
      }

      let plain_ext = {
        let need_p = extended_gcd_need(la, lb, PLAIN);
        let mut ws = vec![0; need_p];
        extended_gcd_in(lhs, rhs, la, lb, &mut ws, PLAIN)
      };
      assert_eq!(
        (
          bigint::from_limbs(&plain_ext.0, false),
          bigint::from_limbs(&plain_ext.1, true),
          bigint::from_limbs(&plain_ext.2, true),
        ),
        big_extended_gcd(&big_a, &big_b)
      );
      let need_e = extended_gcd_need(la, lb, t);
      for fill in [Limb::MAX, 0] {
        let mut work = vec![fill; need_e];
        let got_ext = extended_gcd_in(lhs, rhs, la, lb, &mut work, t);
        assert_eq!(
          got_ext, plain_ext,
          "hgcd extended_gcd mismatch on ({big_a}, {big_b})"
        );
      }

      if !is_one(rhs) {
        let plain_inv = {
          let need_p = inv_mod_need(la, lb, PLAIN);
          let mut ws = vec![0; need_p];
          inv_mod_in(lhs, rhs, &mut ws, PLAIN)
        };
        assert_eq!(
          plain_inv.map(|v| bigint::from_limbs(&v, false)),
          big_a.modinv(&big_b)
        );
        let need_i = inv_mod_need(la, lb, t);
        for fill in [Limb::MAX, 0] {
          let mut work = vec![fill; need_i];
          let got_inv = inv_mod_in(lhs, rhs, &mut work, t);
          assert_eq!(
            got_inv, plain_inv,
            "hgcd inv_mod mismatch on ({big_a}, {big_b})"
          );
        }
      }
    }

    /// Exercises recursive `hgcd`, `hgcd_subdiv_step`, `hgcd_adjust` (including the top-limb carry
    /// case), `matrix_mul` (Strassen and eight-product), `matrix_col0_gt_col1`, and exact tie
    /// preservation across `gcd_in`, `checked_lcm_bits_in`, `extended_gcd_in` and `inv_mod_in` in
    /// 32 limbs on exact-need `Limb::MAX`-filled and zero-filled slices against `PLAIN` (Lehmer).
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn hgcd_matches_lehmer_and_preserves_ties() {
      const N: usize = 32;
      let mut rng = Rng(0x7a3c_3232);
      let full_bits = B * N as u32;
      let max = bigint::max(full_bits, false);

      // Direct check that Strassen's 7-product `matrix_mul` and the 8-product schedule produce
      // identical 2x2 products on multi-limb cofactor matrices.
      {
        let cap = hgcd_matrix_cap(16);
        let mut buf_s = vec![0; 4 * cap];
        let mut buf_8 = vec![0; 4 * cap];
        let mut buf_m = vec![0; 4 * cap];
        let (mut r_s, _) = init_hgcd_matrix(&mut buf_s, 16);
        let (mut r_8, _) = init_hgcd_matrix(&mut buf_8, 16);
        let (mut m_rhs, _) = init_hgcd_matrix(&mut buf_m, 16);
        for k in 0..4 {
          let (a0, a1, a2, a3) = (
            (rng.limb() >> 2).max(1),
            rng.limb() >> 2,
            rng.limb() >> 2,
            (rng.limb() >> 2).max(1),
          );
          r_s.m00[k] = a0;
          r_s.m01[k] = a1;
          r_s.m10[k] = a2;
          r_s.m11[k] = a3;
          r_8.m00[k] = a0;
          r_8.m01[k] = a1;
          r_8.m10[k] = a2;
          r_8.m11[k] = a3;
          m_rhs.m00[k] = (rng.limb() >> 2).max(1);
          m_rhs.m01[k] = rng.limb() >> 2;
          m_rhs.m10[k] = rng.limb() >> 2;
          m_rhs.m11[k] = (rng.limb() >> 2).max(1);
        }
        r_s.n = 4;
        r_8.n = 4;
        m_rhs.n = 4;
        let ws_len_s = matrix_mul_need_upto(cap, cap, LOWERED_HGCD[0]);
        let ws_len_8 = matrix_mul_need_upto(cap, cap, LOWERED_HGCD[2]);
        let mut ws_s = vec![Limb::MAX; ws_len_s];
        let mut ws_8 = vec![Limb::MAX; ws_len_8];
        matrix_mul(&mut r_s, &m_rhs, &mut ws_s, LOWERED_HGCD[0]);
        matrix_mul(&mut r_8, &m_rhs, &mut ws_8, LOWERED_HGCD[2]);
        assert_eq!(r_s.n, r_8.n);
        assert_eq!(r_s.m00, r_8.m00);
        assert_eq!(r_s.m01, r_8.m01);
        assert_eq!(r_s.m10, r_8.m10);
        assert_eq!(r_s.m11, r_8.m11);
      }

      let sets: &[Thresholds] = if cfg!(miri) {
        &LOWERED_HGCD[..1]
      } else {
        &LOWERED_HGCD
      };

      for &t in sets {
        // 1. Equal operands across lengths below and above `gcdext_long` and `gcd_long`.
        let eq_lens: &[usize] = if cfg!(miri) {
          &[7, 8, 12, 24]
        } else {
          &[1, 6, 7, 8, 9, 10, 12, 16, 24, 32]
        };
        for &len in eq_lens {
          let v = rng.significant::<N>(len);
          assert_hgcd_pair_matches_lehmer(&v, &v, t);
        }

        // 2. Constructed HGCD ties `(cu * g, cv * g)` with `g` both below and above
        // `t.gcdext_long` / `t.gcd_long` (so ties surviving a subsequent failed HGCD call run),
        // exercising both slot-0-last and slot-1-last reductions and odd/even `g`.
        let wide_shift = 2 * B + 3;
        let wide_q = BigInt::from(1u8) << wide_shift;
        let wide_q1 = &wide_q + BigInt::from(1u8);
        let mults: Vec<(BigInt, BigInt)> = if cfg!(miri) {
          vec![
            (BigInt::from(3u8), BigInt::from(2u8)),
            (BigInt::from(2u8), BigInt::from(3u8)),
            (BigInt::from(8u8), BigInt::from(5u8)),
            (BigInt::from(5u8), BigInt::from(8u8)),
            (wide_q1.clone(), wide_q.clone()),
            (wide_q, wide_q1),
          ]
        } else {
          vec![
            (BigInt::from(2u8), BigInt::from(1u8)),
            (BigInt::from(1u8), BigInt::from(2u8)),
            (BigInt::from(3u8), BigInt::from(2u8)),
            (BigInt::from(2u8), BigInt::from(3u8)),
            (BigInt::from(5u8), BigInt::from(3u8)),
            (BigInt::from(3u8), BigInt::from(5u8)),
            (BigInt::from(8u8), BigInt::from(5u8)),
            (BigInt::from(5u8), BigInt::from(8u8)),
            (BigInt::from(13u8), BigInt::from(8u8)),
            (BigInt::from(8u8), BigInt::from(13u8)),
            (BigInt::from(34u8), BigInt::from(21u8)),
            (BigInt::from(21u8), BigInt::from(34u8)),
            (wide_q1.clone(), wide_q.clone()),
            (wide_q, wide_q1),
          ]
        };
        let g_lens: &[usize] = if cfg!(miri) {
          &[8, 13]
        } else {
          &[6, 8, 10, 13, 18]
        };
        for &gn in g_lens {
          for parity in [0, 1] {
            let mut g_limbs = rng.significant::<N>(gn);
            if parity == 0 {
              g_limbs[0] |= 1;
            } else {
              g_limbs[0] &= !1;
              if significant_limbs(&g_limbs) == 0 {
                g_limbs[0] = 2.min(Limb::MAX);
              }
            }
            let big_g = bigint::from_limbs(&g_limbs, false);
            for (cu, cv) in &mults {
              let (ua, va) = (cu * &big_g, cv * &big_g);
              if ua <= max && va <= max {
                let lhs: [Limb; N] = bigint::to_limbs_of(&ua, false).expect("fits");
                let rhs: [Limb; N] = bigint::to_limbs_of(&va, false).expect("fits");
                assert_hgcd_pair_matches_lehmer(&lhs, &rhs, t);
              }
            }
          }
        }

        // 3. Explicit `hgcd_adjust` top-limb carry counterexample
        // (`a' = 2^((p + 4) * B) + 2^(p * B) - 2`).
        for p_ce in [3u32, 4, 5] {
          let alpha = (BigInt::from(1u8) << (4 * B)) - BigInt::from(1u8);
          let a_ce = ((&alpha * 2u8) << (p_ce * B))
            + ((BigInt::from(1u8) << (p_ce * B)) - BigInt::from(1u8));
          let b_ce = (&alpha * 3u8) << (p_ce * B);
          if a_ce <= max && b_ce <= max {
            let lhs: [Limb; N] = bigint::to_limbs_of(&a_ce, false).expect("fits");
            let rhs: [Limb; N] = bigint::to_limbs_of(&b_ce, false).expect("fits");
            assert_hgcd_pair_matches_lehmer(&lhs, &rhs, t);
            assert_hgcd_pair_matches_lehmer(&rhs, &lhs, t);
          }
        }

        // 4. Widest Fibonacci pair fitting in 32 limbs (both orders).
        {
          let (mut f0, mut f1) = (BigInt::from(1u8), BigInt::from(2u8));
          while &f0 + &f1 <= max {
            let next = &f0 + &f1;
            f0 = f1;
            f1 = next;
          }
          let a_fib: [Limb; N] = bigint::to_limbs_of(&f1, false).expect("fits");
          let b_fib: [Limb; N] = bigint::to_limbs_of(&f0, false).expect("fits");
          assert_hgcd_pair_matches_lehmer(&a_fib, &b_fib, t);
          assert_hgcd_pair_matches_lehmer(&b_fib, &a_fib, t);
        }

        // 5. Large multi-limb quotient steps (backed-off `hgcd_subdiv_step` and outer fallback
        // division) plus seeded random pairs across parity combinations.
        let draws = if cfg!(miri) { 4 } else { 40 };
        for i in 0..draws {
          let la = t.gcdext_long + (i % (N - t.gcdext_long + 1));
          let lb = if i % 4 == 0 {
            (la / 2).max(1)
          } else {
            1 + (i * 5) % la
          };
          let mut lhs = rng.significant::<N>(la);
          let mut rhs = rng.significant::<N>(lb);
          match i % 3 {
            0 => {
              lhs[0] &= !1;
              rhs[0] |= 1;
              if significant_limbs(&lhs) == 0 {
                lhs[la - 1] = 1;
              }
            }
            1 => {
              lhs[0] |= 1;
              rhs[0] &= !1;
              if significant_limbs(&rhs) == 0 {
                rhs[lb - 1] = 1;
              }
            }
            _ => {
              lhs[0] |= 1;
              rhs[0] |= 1;
            }
          }
          assert_hgcd_pair_matches_lehmer(&lhs, &rhs, t);
        }
      }
    }

    /// Negated inverse `-m^-1 mod 2^64` for an odd `BigInt` modulus `m`, via `BigInt::modinv`.
    fn big_montgomery_inv(modulus: &BigInt) -> u64 {
      let two64 = BigInt::from(1u128 << 64);
      let inv = (modulus % &two64)
        .modinv(&two64)
        .expect("odd modulus has inverse modulo 2^64");
      u64::try_from((&two64 - inv) % &two64).expect("fits u64")
    }

    /// Checks a Montgomery product `got` of `a` and `b` modulo odd `m` at `bits` bits against
    /// `num-bigint`: congruent to `a * b * 2^(-bits)` modulo `m`, equal to `(a * b * r_inv) % m`
    /// when `a < m`, and strictly below `a` when `a >= m`.
    fn assert_montgomery_product<const N: usize>(
      got: &[Limb; N],
      a: &BigInt,
      b: &BigInt,
      m: &BigInt,
      r: &BigInt,
      r_inv: &BigInt,
      bits: u32,
    ) {
      assert!(fits_bits(got, bits), "{got:x?} fits {bits} bits");
      let big_got = bigint::from_limbs(got, false);
      assert_eq!(
        (&big_got * r) % m,
        (a * b) % m,
        "congruence for {a} * {b} mod {m} at {bits} bits"
      );
      if a < m {
        assert_eq!(
          big_got,
          (a * b * r_inv) % m,
          "reduced range for {a} * {b} mod {m} at {bits} bits"
        );
      } else {
        assert!(
          big_got < *a,
          "unreduced bound for {a} * {b} mod {m} at {bits} bits: got {big_got}"
        );
      }
    }

    /// Checks `mul_redc_bits`, `mul_redc_bits_at`, `mul_redc_cios`, `mul_redc_in`,
    /// `square_redc_bits`, `square_redc_bits_at` and `square_redc_in` at every width from 1 to
    /// `B * N` bits (or 1, `B` and `B * N` under Miri), against `num-bigint` and each other.
    fn montgomery_at_every_width<const N: usize>() {
      let mut rng = Rng(0x4830_a11b ^ N as u64);
      let top = B * N as u32;
      let widths: Vec<u32> = if cfg!(miri) {
        let mut w = vec![1, B, top];
        w.retain(|&bits| bits <= top);
        w.sort_unstable();
        w.dedup();
        w
      } else {
        (1..=top).collect()
      };
      let draws = if cfg!(miri) {
        2
      } else if B <= 16 {
        30
      } else {
        6
      };
      for bits in widths {
        let r = BigInt::from(1u8) << bits;
        let max = &r - 1u8;
        let mut moduli = vec![BigInt::from(1u8), max.clone()];
        if BigInt::from(3u8) <= max {
          moduli.push(BigInt::from(3u8));
        }
        if bits >= 2 {
          moduli.push((BigInt::from(1u8) << (bits - 1)) | BigInt::from(1u8));
        }
        for _ in 0..draws {
          let draw = zero_extend(&rng.limbs::<N>(), bits);
          moduli.push(bigint::from_limbs(&draw, false) | BigInt::from(1u8));
        }
        moduli.sort_unstable();
        moduli.dedup();
        for m in &moduli {
          let m_limbs: [Limb; N] = bigint::to_limbs_of(m, false).expect("fits");
          let inv = big_montgomery_inv(m);
          let inv_limb = montgomery_limb_inverse(m_limbs[0], inv);
          let r_inv = r.modinv(m).expect("odd modulus");
          let m_sig = significant_limbs(&m_limbs);

          let mut operands = vec![BigInt::ZERO, BigInt::from(1u8), m - 1u8, max.clone()];
          for _ in 0..draws {
            let draw = bigint::from_limbs(&zero_extend(&rng.limbs::<N>(), bits), false);
            if *m > BigInt::ZERO {
              operands.push(&draw % m);
            }
            operands.push(draw);
          }
          operands.retain(|v| *v <= max);
          operands.sort_unstable();
          operands.dedup();
          let op_limbs: Vec<[Limb; N]> = operands
            .iter()
            .map(|v| bigint::to_limbs_of(v, false).expect("fits"))
            .collect();

          for (a, x) in operands.iter().zip(&op_limbs) {
            let a_sig = significant_limbs(x);
            let sq = square_redc_bits(x, &m_limbs, inv, bits).expect("valid inv");
            let self_prod = mul_redc_bits(x, x, &m_limbs, inv, bits).expect("valid inv");
            assert_eq!(sq, self_prod, "square_redc({a}) mod {m} at {bits} bits");
            assert_eq!(
              square_redc_bits_at(x, &m_limbs, inv, bits, crate::layout::Work::Heap),
              Some(sq)
            );
            if a_sig > 0 {
              let sq_need = square_redc_need(a_sig, m_sig, bits, THRESHOLDS);
              let mut work = vec![Limb::MAX; sq_need];
              assert_eq!(
                square_redc_in(x, &m_limbs, inv_limb, bits, &mut work, THRESHOLDS),
                sq
              );
            }
            for (b, y) in operands.iter().zip(&op_limbs) {
              let prod = mul_redc_bits(x, y, &m_limbs, inv, bits).expect("valid inv");
              assert_montgomery_product(&prod, a, b, m, &r, &r_inv, bits);
              assert_eq!(
                mul_redc_bits_at(x, y, &m_limbs, inv, bits, crate::layout::Work::Heap),
                Some(prod)
              );
              let cios = mul_redc_cios(x, y, &m_limbs, inv_limb, bits);
              assert_eq!(cios, prod, "CIOS for {a} * {b} mod {m} at {bits} bits");
              let b_sig = significant_limbs(y);
              if a_sig > 0 && b_sig > 0 {
                let need = mul_redc_need(a_sig, b_sig, m_sig, bits, THRESHOLDS);
                let mut work = vec![Limb::MAX; need];
                assert_eq!(
                  mul_redc_in(x, y, &m_limbs, inv_limb, bits, &mut work, THRESHOLDS),
                  prod
                );
              }
            }
          }
        }
      }
    }

    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn montgomery_products_at_every_width() {
      montgomery_at_every_width::<1>();
      montgomery_at_every_width::<2>();
    }

    /// Checks `mul_redc_cios` and `mul_redc_on::<N, 5>` on the same operands around the Karatsuba
    /// threshold (16 limbs for `u128` and 32 for the others), at full width and at `B * N - 3`
    /// bits, including unreduced operands at and above the modulus.
    #[inline(never)]
    fn check_montgomery_around_threshold<const N: usize>() {
      let mut rng = Rng(0x742e_5801 ^ N as u64);
      for bits in [B * N as u32, B * N as u32 - 3] {
        let r = BigInt::from(1u8) << bits;
        let max = max_of_bits::<N>(bits);
        let mut moduli = vec![max];
        for _ in 0..3 {
          let mut m = zero_extend(&rng.limbs::<N>(), bits);
          m[0] |= 1;
          moduli.push(m);
        }
        for m_limbs in &moduli {
          let m = bigint::from_limbs(m_limbs, false);
          let inv = big_montgomery_inv(&m);
          let inv_limb = montgomery_limb_inverse(m_limbs[0], inv);
          let r_inv = r.modinv(&m).expect("odd modulus");
          let mut pairs = vec![(*m_limbs, *m_limbs), (max, max)];
          for _ in 0..10 {
            let lhs = zero_extend(&rng.limbs::<N>(), bits);
            let rhs = zero_extend(&rng.limbs::<N>(), bits);
            pairs.push((lhs, rhs));
          }
          for (x, y) in &pairs {
            let (a, b) = (bigint::from_limbs(x, false), bigint::from_limbs(y, false));
            let cios = mul_redc_cios(x, y, m_limbs, inv_limb, bits);
            let sep = mul_redc_on::<N, 5>(x, y, m_limbs, inv_limb, bits);
            let shell = mul_redc_bits(x, y, m_limbs, inv, bits).expect("valid inv");
            let heap =
              mul_redc_bits_at(x, y, m_limbs, inv, bits, crate::layout::Work::Heap)
                .expect("valid inv");
            assert_eq!(cios, sep, "{a} * {b} mod {m} at {bits} bits");
            assert_eq!(shell, cios);
            assert_eq!(heap, cios);
            assert_montgomery_product(&cios, &a, &b, &m, &r, &r_inv, bits);
          }
        }
      }
    }

    #[test]
    fn montgomery_forms_agree_around_the_threshold() {
      if cfg!(miri) {
        return;
      }
      check_montgomery_around_threshold::<15>();
      check_montgomery_around_threshold::<16>();
      check_montgomery_around_threshold::<17>();
      check_montgomery_around_threshold::<31>();
      check_montgomery_around_threshold::<32>();
      check_montgomery_around_threshold::<33>();
    }

    /// Rejects every wrong `inv` and every even modulus at `widths::<N>()` for `N` from 1 to 3,
    /// while zero bits return `Some([0; N])` with any `inv`.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn montgomery_rejects_every_wrong_inverse() {
      fn check<const N: usize>() {
        let mut even = [0; N];
        if N > 0 {
          even[0] = 2;
        }
        for bits in widths::<N>() {
          if bits == 0 {
            for inv in [0, 1, 42, u64::MAX] {
              assert_eq!(mul_redc_bits(&[0; N], &[0; N], &[0; N], inv, 0), Some([0; N]));
              assert_eq!(square_redc_bits(&[0; N], &[0; N], inv, 0), Some([0; N]));
              assert_eq!(
                mul_redc_bits_at(&[0; N], &[0; N], &[0; N], inv, 0, crate::layout::Work::Heap),
                Some([0; N])
              );
              assert_eq!(
                square_redc_bits_at(&[0; N], &[0; N], inv, 0, crate::layout::Work::Heap),
                Some([0; N])
              );
            }
            continue;
          }
          // Zero modulus is always rejected.
          for inv in [0, 1, u64::MAX] {
            assert_eq!(mul_redc_bits(&[0; N], &[0; N], &[0; N], inv, bits), None);
            assert_eq!(square_redc_bits(&[0; N], &[0; N], inv, bits), None);
          }
          // Even nonzero modulus when `bits >= 2`.
          if bits >= 2 {
            for inv in [0, 1, u64::MAX] {
              assert_eq!(mul_redc_bits(&[0; N], &[0; N], &even, inv, bits), None);
              assert_eq!(square_redc_bits(&[0; N], &even, inv, bits), None);
            }
          }
          // Odd modulus `max_of_bits(bits)`: flip bit 0 and bit `min(63, bits - 1)`.
          let m_limbs = max_of_bits::<N>(bits);
          let m = bigint::from_limbs(&m_limbs, false);
          let inv = big_montgomery_inv(&m);
          let high_bit = bits.min(64) - 1;
          for bad in [inv ^ 1, inv ^ (1u64 << high_bit)] {
            assert_eq!(mul_redc_bits(&m_limbs, &m_limbs, &m_limbs, bad, bits), None);
            assert_eq!(square_redc_bits(&m_limbs, &m_limbs, bad, bits), None);
            assert_eq!(
              mul_redc_bits_at(&m_limbs, &m_limbs, &m_limbs, bad, bits, crate::layout::Work::Heap),
              None
            );
            assert_eq!(
              square_redc_bits_at(&m_limbs, &m_limbs, bad, bits, crate::layout::Work::Heap),
              None
            );
          }
          if bits >= 2 {
            // `max_of_bits(bits) > 1` is congruent to -1, so its `inv` is 1, not `u64::MAX`.
            assert_eq!(mul_redc_bits(&m_limbs, &m_limbs, &m_limbs, u64::MAX, bits), None);
            assert_eq!(square_redc_bits(&m_limbs, &m_limbs, u64::MAX, bits), None);
          }
        }
      }
      let empty: [Limb; 0] = [];
      assert_eq!(
        mul_redc_bits::<0>(&empty, &empty, &empty, 7, 0),
        Some(empty)
      );
      assert_eq!(square_redc_bits::<0>(&empty, &empty, 7, 0), Some(empty));
      check::<1>();
      check::<2>();
      check::<3>();
    }

    /// `montgomery_limb_inverse(m0, inv).wrapping_mul(m0) == Limb::MAX` for odd `m0`, verifying
    /// the 128-bit Newton lift as well as every narrower limb width.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn montgomery_inverse_is_lifted() {
      let check = |m0: Limb| {
        let inv = big_montgomery_inv(&BigInt::from(m0));
        let lifted = montgomery_limb_inverse(m0, inv);
        assert_eq!(lifted.wrapping_mul(m0), Limb::MAX, "m0={m0:#x}");
      };
      for m0 in [1, 3, Limb::MAX, HIGH + 1] {
        check(m0);
      }
      let mut rng = Rng(0x11f7_0dd5);
      let count = if cfg!(miri) { 100 } else { 1000 };
      for _ in 0..count {
        check(rng.limb() | 1);
      }
    }

    /// Checks `inv_ring_bits` and `inv_ring_bits_at` at `widths::<N>()` and 5, 6 and 10 bits where
    /// they fit: exhaustive up to 10 bits, and seeded draws above.
    fn inverses_at_every_width<const N: usize>() {
      let mut rng = Rng(0x1b72_1965 ^ N as u64);
      let top = B * N as u32;
      let mut widths = widths::<N>();
      for extra in [5, 6, 10] {
        if extra <= top {
          widths.push(extra);
        }
      }
      widths.sort_unstable();
      widths.dedup();
      let draws = if cfg!(miri) { 20 } else { 200 };
      for bits in widths {
        if bits == 0 {
          assert_eq!(inv_ring_bits(&[0; N], 0), Some([0; N]));
          assert_eq!(
            inv_ring_bits_at(&[0; N], 0, crate::layout::Work::Heap),
            Some([0; N])
          );
          continue;
        }
        let modulus = BigInt::from(1u8) << bits;
        let check_val = |x: &[Limb; N]| {
          let got = inv_ring_bits(x, bits);
          assert_eq!(
            inv_ring_bits_at(x, bits, crate::layout::Work::Heap),
            got,
            "{x:x?} at {bits} bits"
          );
          if x[0] & 1 == 0 {
            assert_eq!(got, None, "even {x:x?} at {bits} bits");
          } else {
            let inv = got.expect("odd value has inverse");
            assert!(fits_bits(&inv, bits), "{inv:x?} fits {bits} bits");
            let prod = bigint::from_limbs(x, false) * bigint::from_limbs(&inv, false);
            assert_eq!(
              prod % &modulus,
              BigInt::from(1u8),
              "{x:x?} * {inv:x?} mod 2^{bits}"
            );
          }
        };
        if bits <= 10 && !cfg!(miri) {
          for v in 0..(1u32 << bits) {
            let limbs: [Limb; N] = bigint::to_limbs_of(&BigInt::from(v), false).expect("fits");
            check_val(&limbs);
          }
        } else {
          check_val(&[0; N]);
          check_val(&one::<N>());
          check_val(&max_of_bits::<N>(bits));
          for _ in 0..draws {
            let draw = zero_extend(&rng.limbs::<N>(), bits);
            check_val(&draw);
          }
        }
      }
    }

    #[inline(never)]
    fn check_inv_ring_at_64() {
      let mut rng = Rng(0x6464_1b72);
      for bits in [B * 64, B * 64 - 5] {
        let modulus = BigInt::from(1u8) << bits;
        let mut samples = vec![one::<64>(), max_of_bits::<64>(bits)];
        for _ in 0..4 {
          let mut draw = zero_extend(&rng.limbs::<64>(), bits);
          draw[0] |= 1;
          samples.push(draw);
        }
        for x in &samples {
          let inv = inv_ring_bits(x, bits).expect("odd");
          assert_eq!(
            inv_ring_bits_at(x, bits, crate::layout::Work::Heap),
            Some(inv)
          );
          assert!(fits_bits(&inv, bits));
          let prod = bigint::from_limbs(x, false) * bigint::from_limbs(&inv, false);
          assert_eq!(prod % &modulus, BigInt::from(1u8));
        }
      }
    }

    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn ring_inverses_match_their_product() {
      let empty: [Limb; 0] = [];
      assert_eq!(inv_ring_bits::<0>(&empty, 0), Some(empty));
      inverses_at_every_width::<1>();
      inverses_at_every_width::<2>();
      inverses_at_every_width::<3>();
      inverses_at_every_width::<8>();
      if !cfg!(miri) {
        check_inv_ring_at_64();
      }
    }

    /// Runs `invert_odd`, `inv_ring_in`, `mul_redc_in` and `square_redc_in` on slices of exact
    /// `*_need` length filled with `Limb::MAX` and with zeros, at lowered thresholds (`LOWERED`)
    /// and `THRESHOLDS`.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn montgomery_bodies_in_exactly_their_working_space() {
      let mut rng = Rng(0x4830_1212);
      let lowered_inv = Thresholds {
        low_product: 2,
        karatsuba: 2,
        ..THRESHOLDS
      };
      let max_len = if cfg!(miri) { 6 } else { 12 };
      for t in [lowered_inv, LOWERED[0], THRESHOLDS] {
        for len in 1..=max_len {
          let mut value: Vec<Limb> = (0..len).map(|_| rng.limb()).collect();
          value[0] |= 1;
          let need = invert_odd_scratch(len, t);
          for fill in [Limb::MAX, 0] {
            let mut x = vec![fill; len];
            let mut e = vec![fill; len];
            let mut scratch = vec![fill; need];
            invert_odd(&mut x, &value, &mut e, &mut scratch, t);
            let modulus = BigInt::from(1u8) << (B * len as u32);
            let prod = bigint::from_limbs(&value, false) * bigint::from_limbs(&x, false);
            assert_eq!(prod % modulus, BigInt::from(1u8), "invert_odd len={len}");
          }
        }
      }

      let full_bits = B * 12;
      let r = BigInt::from(1u8) << full_bits;
      let step = if cfg!(miri) { 4 } else { 2 };
      for t in [LOWERED[0], LOWERED[2], THRESHOLDS] {
        for m_len in (1..=12).step_by(step) {
          let mut m_limbs = rng.significant::<12>(m_len);
          m_limbs[0] |= 1;
          let m_cur = significant_limbs(&m_limbs);
          let m = bigint::from_limbs(&m_limbs, false);
          let inv = big_montgomery_inv(&m);
          let inv_limb = montgomery_limb_inverse(m_limbs[0], inv);
          let r_inv = r.modinv(&m).expect("odd");

          let inv_need = inv_ring_need(12, t);
          for mut work in [vec![Limb::MAX; inv_need], vec![0; inv_need]] {
            let got_inv = inv_ring_in(&m_limbs, full_bits, &mut work, t);
            assert_eq!(
              (bigint::from_limbs(&m_limbs, false) * bigint::from_limbs(&got_inv, false)) % &r,
              BigInt::from(1u8)
            );
          }

          for la in (1..=12).step_by(step) {
            let lhs = rng.significant::<12>(la);
            let big_a = bigint::from_limbs(&lhs, false);
            let sq_need = square_redc_need(la, m_cur, full_bits, t);
            for mut work in [vec![Limb::MAX; sq_need], vec![0; sq_need]] {
              let sq = square_redc_in(&lhs, &m_limbs, inv_limb, full_bits, &mut work, t);
              assert_montgomery_product(&sq, &big_a, &big_a, &m, &r, &r_inv, full_bits);
            }
            for lb in (1..=12).step_by(step) {
              let rhs = rng.significant::<12>(lb);
              let big_b = bigint::from_limbs(&rhs, false);
              let need = mul_redc_need(la, lb, m_cur, full_bits, t);
              for mut work in [vec![Limb::MAX; need], vec![0; need]] {
                let prod = mul_redc_in(&lhs, &rhs, &m_limbs, inv_limb, full_bits, &mut work, t);
                assert_montgomery_product(&prod, &big_a, &big_b, &m, &r, &r_inv, full_bits);
              }
            }
          }
        }
      }
    }

    /// Checks `inv_ring_need`, `mul_redc_need` and `square_redc_need` against their closed-form
    /// bounds and shell array counts across every pair of lengths up to 1024 limbs (64 under Miri)
    /// and at a stride up to 8192 limbs.
    #[test]
    fn montgomery_within_its_bound() {
      assert_eq!(inv_ring_bound(0, THRESHOLDS), 0);
      assert_eq!(mul_redc_bound(0, THRESHOLDS), 0);
      assert_eq!(square_redc_bound(0, THRESHOLDS), 0);
      let widest = if cfg!(miri) { 64 } else { 1024 };
      let mut max_mul_scratch = 0;
      let mut max_sq_scratch = 0;
      let mut max_inv_scratch = 0;
      for n in 0..=widest {
        if n >= 1 {
          for a in 1..=n {
            max_mul_scratch = max_mul_scratch.max(multiply_need(n, a, THRESHOLDS));
          }
          max_sq_scratch = max_sq_scratch.max(square_need(n, THRESHOLDS));
          max_inv_scratch = max_inv_scratch.max(invert_odd_scratch(n, THRESHOLDS));
        }

        let ir_bound = inv_ring_bound(n, THRESHOLDS);
        let ir_shell = inv_ring_bound(n, inv_ring_thresholds(n));
        assert!(ir_bound <= inv_ring_fast_arrays(n) * n, "inv_ring fast {n}");
        assert!(ir_shell <= inv_ring_arrays(n) * n, "inv_ring shell {n}");
        let max_ir_need = if n <= 1 { 0 } else { n + max_inv_scratch };
        assert!(max_ir_need <= ir_bound, "inv_ring need {n}");

        let mr_bound = mul_redc_bound(n, THRESHOLDS);
        assert!(mr_bound <= mul_redc_fast_arrays(n) * n, "mul_redc fast {n}");
        assert!(
          mul_redc_shell_bound(n) <= mul_redc_arrays(n) * n,
          "mul_redc shell {n}"
        );
        if n >= THRESHOLDS.karatsuba {
          assert!(2 * n + max_mul_scratch <= mr_bound, "mul_redc need {n}");
        }

        let sr_bound = square_redc_bound(n, THRESHOLDS);
        let sr_shell = square_redc_bound(n, square_redc_thresholds(n));
        assert!(
          sr_bound <= square_redc_fast_arrays(n) * n,
          "square_redc fast {n}"
        );
        assert!(sr_shell <= square_redc_arrays(n) * n, "square_redc shell {n}");
        let max_sr_need = if n == 0 { 0 } else { 2 * n + max_sq_scratch };
        assert!(max_sr_need <= sr_bound, "square_redc need {n}");
      }
      if bigint::tier().is_full() {
        for n in (1024..=8192).step_by(37) {
          let ir_bound = inv_ring_bound(n, THRESHOLDS);
          assert!(ir_bound <= inv_ring_fast_arrays(n) * n, "{n} limbs");
          assert!(
            inv_ring_bound(n, inv_ring_thresholds(n)) <= inv_ring_arrays(n) * n,
            "{n} limbs"
          );
          assert!(inv_ring_need(n, THRESHOLDS) <= ir_bound, "{n} limbs");

          let mr_bound = mul_redc_bound(n, THRESHOLDS);
          assert!(mr_bound <= mul_redc_fast_arrays(n) * n, "{n} limbs");
          assert!(
            mul_redc_shell_bound(n) <= mul_redc_arrays(n) * n,
            "{n} limbs"
          );
          let bits = B * n as u32;
          assert!(
            mul_redc_need(n, n, n, bits, THRESHOLDS) <= mr_bound,
            "{n} limbs"
          );
          assert!(
            mul_redc_need(n, n / 2 + 1, 1, bits, THRESHOLDS) <= mr_bound,
            "{n} limbs"
          );

          let sr_bound = square_redc_bound(n, THRESHOLDS);
          assert!(sr_bound <= square_redc_fast_arrays(n) * n, "{n} limbs");
          assert!(
            square_redc_bound(n, square_redc_thresholds(n)) <= square_redc_arrays(n) * n,
            "{n} limbs"
          );
          assert!(square_redc_need(n, n, bits, THRESHOLDS) <= sr_bound, "{n} limbs");
        }
      }
    }

    /// Checks `rem_wide_in` across lowered and default thresholds on `Limb::MAX`-filled and
    /// zero-filled buffers of exact `rem_wide_total_need` length against `num-bigint`.
    fn check_wide_rem<const N: usize>(low: &[Limb; N], high: &[Limb; N], divisor: &[Limb; N]) {
      let mn = significant_limbs(divisor);
      assert!(mn >= 1);
      let mut pair = Vec::with_capacity(2 * N);
      pair.extend_from_slice(low);
      pair.extend_from_slice(high);
      let pn = pair.len();
      let pn_sig = slice_significant(&pair);
      let expected = bigint::from_limbs(&pair, false) % bigint::from_limbs(divisor, false);
      for t in [LOWERED[0], LOWERED[2], THRESHOLDS] {
        let need = rem_wide_total_need(pn_sig, mn, t).max(pn);
        for fill in [Limb::MAX, 0] {
          let mut work = vec![fill; need];
          work[..pn].copy_from_slice(&pair);
          let mut out = vec![fill; mn];
          rem_wide_in(&mut out, &mut work, pn, &divisor[..mn], t);
          assert_eq!(
            bigint::from_limbs(&out, false),
            expected,
            "rem_wide_in N={N} pn_sig={pn_sig} mn={mn}"
          );
        }
      }
    }

    /// Exercises `wide_remainders` at width `N`: one-limb and multi-limb divisors, unreduced high
    /// halves (`high == divisor`, `divisor - 1`, `divisor + 1`, `MAX`), and random pairs.
    fn wide_remainders_at<const N: usize>(seed: u64) {
      let mut rng = Rng(seed);
      let zero = [0; N];
      let one_val = one::<N>();
      let max_val = [Limb::MAX; N];
      let mut high_top = [0; N];
      high_top[N - 1] = HIGH;
      let mut high_plus_one = high_top;
      high_plus_one[0] |= 1;

      let mut divisors = vec![one_val, max_val, high_top, high_plus_one];
      if Limb::MAX >= 2 {
        let mut two = [0; N];
        two[0] = 2;
        divisors.push(two);
      }
      let mut limb_max_1 = [0; N];
      limb_max_1[0] = Limb::MAX;
      divisors.push(limb_max_1);
      let mut limb_high_1 = [0; N];
      limb_high_1[0] = HIGH;
      divisors.push(limb_high_1);

      let draws = if cfg!(miri) { 3 } else { 8 };
      for len in 1..=N {
        for _ in 0..draws {
          divisors.push(rng.significant::<N>(len));
        }
      }

      for d in &divisors {
        check_wide_rem(&zero, &zero, d);
        check_wide_rem(&max_val, &zero, d);
        check_wide_rem(&zero, d, d);
        check_wide_rem(&max_val, d, d);
        check_wide_rem(&max_val, &max_val, d);
        if !eq(d, &one_val) {
          let d_minus_1 = overflowing_sub(d, &one_val).0;
          check_wide_rem(&zero, &d_minus_1, d);
          check_wide_rem(&max_val, &d_minus_1, d);
        }
        if !eq(d, &max_val) {
          let d_plus_1 = overflowing_add(d, &one_val).0;
          check_wide_rem(&zero, &d_plus_1, d);
          check_wide_rem(&one_val, &d_plus_1, d);
        }
        for _ in 0..draws {
          let low = rng.limbs::<N>();
          let high = rng.limbs::<N>();
          check_wide_rem(&low, &high, d);
        }
      }
    }

    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn wide_remainders() {
      let mut rng = Rng(0x4820_0001);
      for len in 0..=6 {
        for d in [1, 2.min(Limb::MAX), HIGH, HIGH | 1, Limb::MAX] {
          for _ in 0..6 {
            let limbs: Vec<Limb> = (0..len).map(|_| rng.limb()).collect();
            let got = remainder_by_limb(&limbs, d);
            let expected = bigint::from_limbs(&limbs, false) % BigInt::from(d);
            assert_eq!(BigInt::from(got), expected, "remainder_by_limb len={len} d={d}");
          }
        }
      }
      wide_remainders_at::<1>(0x4820_0101);
      wide_remainders_at::<2>(0x4820_0102);
      wide_remainders_at::<3>(0x4820_0103);
      wide_remainders_at::<4>(0x4820_0104);
      if !cfg!(miri) {
        wide_remainders_at::<9>(0x4820_0109);
      }
    }

    /// Checks `mul_mod`, `add_mod`, `sub_mod`, `neg_mod`, `inv_mod`, their `*_at` heap twins, and
    /// their `*_in` bodies on exact-need dirty working buffers at width `N >= 1`.
    fn modular_family_at<const N: usize>(seed: u64) {
      let mut rng = Rng(seed);
      let zero = [0; N];
      let one_val = one::<N>();
      let max_val = [Limb::MAX; N];
      let mut high_top = [0; N];
      high_top[N - 1] = HIGH;
      let mut high_odd = high_top;
      high_odd[0] |= 1;

      assert_eq!(mul_mod(&one_val, &one_val, &zero), None);
      assert_eq!(add_mod(&one_val, &one_val, &zero), None);
      assert_eq!(sub_mod(&one_val, &one_val, &zero), None);
      assert_eq!(neg_mod(&one_val, &zero), None);
      assert_eq!(inv_mod(&one_val, &zero), None);
      assert_eq!(mul_mod_at(&one_val, &one_val, &zero, crate::layout::Work::Heap), None);
      assert_eq!(add_mod_at(&one_val, &one_val, &zero, crate::layout::Work::Heap), None);
      assert_eq!(sub_mod_at(&one_val, &one_val, &zero, crate::layout::Work::Heap), None);
      assert_eq!(neg_mod_at(&one_val, &zero, crate::layout::Work::Heap), None);
      assert_eq!(inv_mod_at(&one_val, &zero, crate::layout::Work::Heap), None);

      let mut moduli = vec![one_val, max_val, high_top, high_odd];
      if Limb::MAX >= 2 {
        let mut two = [0; N];
        two[0] = 2;
        moduli.push(two);
      }
      let draws = if cfg!(miri) { 2 } else { 5 };
      for len in 1..=N {
        for _ in 0..draws {
          moduli.push(rng.significant::<N>(len));
        }
      }

      let mut operands = vec![zero, one_val, max_val, high_top, high_odd];
      for len in 1..=N {
        for _ in 0..draws {
          operands.push(rng.significant::<N>(len));
        }
      }

      for m in &moduli {
        let big_m = bigint::from_limbs(m, false);
        let mn = significant_limbs(m);
        for a in &operands {
          let big_a = bigint::from_limbs(a, false);
          let la = significant_limbs(a);

          let expected_neg = (&big_m - (&big_a % &big_m)) % &big_m;
          let got_neg = neg_mod(a, m).expect("nonzero modulus");
          assert_eq!(neg_mod_at(a, m, crate::layout::Work::Heap), Some(got_neg));
          assert_eq!(bigint::from_limbs(&got_neg, false), expected_neg);
          if rem_slice_takes_work(&a[..la], &m[..mn]) {
            for t in [LOWERED[0], THRESHOLDS] {
              let need = rem_slice_need(la, mn, t);
              for fill in [Limb::MAX, 0] {
                let mut work = vec![fill; need];
                assert_eq!(neg_mod_in(a, m, &mut work, t), got_neg);
              }
            }
          }

          let expected_inv = if big_m == BigInt::from(1u8) {
            Some(BigInt::from(0u8))
          } else {
            big_a.modinv(&big_m)
          };
          let got_inv = inv_mod(a, m).expect("nonzero modulus");
          assert_eq!(inv_mod_at(a, m, crate::layout::Work::Heap), Some(got_inv));
          assert_eq!(got_inv.map(|v| bigint::from_limbs(&v, false)), expected_inv);
          if la >= 1 && !is_one(m) {
            for t in [LOWERED[0], THRESHOLDS] {
              let need = inv_mod_need(la, mn, t);
              for fill in [Limb::MAX, 0] {
                let mut work = vec![fill; need];
                assert_eq!(inv_mod_in(a, m, &mut work, t), got_inv);
              }
            }
          }

          for b in &operands {
            let big_b = bigint::from_limbs(b, false);
            let lb = significant_limbs(b);

            let expected_add = (&big_a + &big_b) % &big_m;
            let got_add = add_mod(a, b, m).expect("nonzero modulus");
            assert_eq!(add_mod_at(a, b, m, crate::layout::Work::Heap), Some(got_add));
            assert_eq!(bigint::from_limbs(&got_add, false), expected_add);

            let expected_sub = ((&big_a % &big_m) + &big_m - (&big_b % &big_m)) % &big_m;
            let got_sub = sub_mod(a, b, m).expect("nonzero modulus");
            assert_eq!(sub_mod_at(a, b, m, crate::layout::Work::Heap), Some(got_sub));
            assert_eq!(bigint::from_limbs(&got_sub, false), expected_sub);

            if mn >= 2 {
              for t in [LOWERED[0], THRESHOLDS] {
                let need = add_mod_need(&a[..la], &b[..lb], &m[..mn], t);
                if need > 0 {
                  for fill in [Limb::MAX, 0] {
                    let mut work = vec![fill; need];
                    assert_eq!(add_mod_in(a, b, m, &mut work, t), got_add);
                    let mut work_sub = vec![fill; need];
                    assert_eq!(sub_mod_in(a, b, m, &mut work_sub, t), got_sub);
                  }
                }
              }
            }

            let expected_mul = (&big_a * &big_b) % &big_m;
            let got_mul = mul_mod(a, b, m).expect("nonzero modulus");
            assert_eq!(mul_mod_at(a, b, m, crate::layout::Work::Heap), Some(got_mul));
            assert_eq!(bigint::from_limbs(&got_mul, false), expected_mul);
            if la >= 1 && lb >= 1 && !is_one(m) {
              for t in [LOWERED[0], THRESHOLDS] {
                let need = mul_mod_need(la, lb, mn, t);
                for fill in [Limb::MAX, 0] {
                  let mut work = vec![fill; need];
                  assert_eq!(mul_mod_in(a, b, m, &mut work, t), got_mul);
                }
              }
            }
          }
        }
      }
    }

    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn modular_family() {
      let empty: [Limb; 0] = [];
      assert_eq!(mul_mod(&empty, &empty, &empty), None);
      assert_eq!(add_mod(&empty, &empty, &empty), None);
      assert_eq!(sub_mod(&empty, &empty, &empty), None);
      assert_eq!(neg_mod(&empty, &empty), None);
      assert_eq!(inv_mod(&empty, &empty), None);
      assert_eq!(mul_mod_at(&empty, &empty, &empty, crate::layout::Work::Heap), None);
      assert_eq!(add_mod_at(&empty, &empty, &empty, crate::layout::Work::Heap), None);
      assert_eq!(sub_mod_at(&empty, &empty, &empty, crate::layout::Work::Heap), None);
      assert_eq!(neg_mod_at(&empty, &empty, crate::layout::Work::Heap), None);
      assert_eq!(inv_mod_at(&empty, &empty, crate::layout::Work::Heap), None);

      if B == 8 && !cfg!(miri) {
        for m in 1..=Limb::MAX {
          let mu = m as u32;
          let ma = [m];
          for a in (0..=Limb::MAX).step_by(9) {
            let au = a as u32;
            let aa = [a];
            assert_eq!(neg_mod(&aa, &ma), Some([((mu - (au % mu)) % mu) as Limb]));
            let inv = inv_mod(&aa, &ma).expect("m > 0");
            if m == 1 {
              assert_eq!(inv, Some([0]));
            } else if let Some([x]) = inv {
              assert_eq!((au * x as u32) % mu, 1);
            } else {
              assert!((1..mu).all(|x| (au * x) % mu != 1));
            }
            for b in (0..=Limb::MAX).step_by(11) {
              let bu = b as u32;
              let ba = [b];
              assert_eq!(add_mod(&aa, &ba, &ma), Some([((au + bu) % mu) as Limb]));
              assert_eq!(
                sub_mod(&aa, &ba, &ma),
                Some([((au + mu - (bu % mu)) % mu) as Limb])
              );
              assert_eq!(mul_mod(&aa, &ba, &ma), Some([((au * bu) % mu) as Limb]));
            }
          }
        }
      }

      modular_family_at::<1>(0x4820_0201);
      modular_family_at::<2>(0x4820_0202);
      modular_family_at::<3>(0x4820_0203);
      if !cfg!(miri) {
        modular_family_at::<9>(0x4820_0209);
      }
    }

    /// Checks `mul_mod_need`, `add_mod_need`, `rem_slice_need` and `inv_mod_need` against their
    /// closed-form bounds and shell array counts up to 1024 limbs (64 under Miri) and strided to
    /// 8192 limbs.
    #[test]
    fn modular_within_its_bound() {
      assert_eq!(mul_mod_bound(0, THRESHOLDS), 0);
      assert_eq!(add_mod_bound(0, THRESHOLDS), 0);
      assert_eq!(neg_mod_bound(0, THRESHOLDS), 0);
      assert_eq!(inv_mod_bound(0, THRESHOLDS), 0);
      assert_eq!(pow_mod_bound(0, THRESHOLDS), 0);
      let widest = if cfg!(miri) { 64 } else { 1024 };
      for n in 0..=widest {
        let mm_bound = mul_mod_bound(n, THRESHOLDS);
        let am_bound = add_mod_bound(n, THRESHOLDS);
        let nm_bound = neg_mod_bound(n, THRESHOLDS);
        let im_bound = inv_mod_bound(n, THRESHOLDS);
        let pm_bound = pow_mod_bound(n, THRESHOLDS);
        assert!(mm_bound <= mul_mod_arrays(n).saturating_mul(n), "mul_mod arrays {n}");
        assert!(am_bound <= add_mod_arrays(n).saturating_mul(n), "add_mod arrays {n}");
        assert!(nm_bound <= neg_mod_arrays(n).saturating_mul(n), "neg_mod arrays {n}");
        assert!(im_bound <= inv_mod_arrays(n).saturating_mul(n), "inv_mod arrays {n}");
        assert!(pm_bound <= pow_mod_arrays(n).saturating_mul(n), "pow_mod arrays {n}");
        if n >= 1 {
          let cap = table_arrays(n) * n;
          let max_exp_bits = B.saturating_mul(n as u32);
          for mn in [1, n / 2, n.saturating_sub(THRESHOLDS.division_halves), n] {
            if mn == 0 || mn > n {
              continue;
            }
            assert!(
              mul_mod_need(n, n, mn, THRESHOLDS) <= mm_bound,
              "mul_mod need n={n} mn={mn}"
            );
            let rem_n = rem_slice_need(n, mn, THRESHOLDS);
            assert!(rem_n <= nm_bound, "neg_mod need n={n} mn={mn}");
            if mn >= 2 {
              assert!(mn + rem_n <= am_bound, "add_mod need n={n} mn={mn}");
            }
            if (B as usize).saturating_mul(n) > 128 {
              assert!(
                inv_mod_need(n, mn, THRESHOLDS) <= im_bound,
                "inv_mod need n={n} mn={mn}"
              );
            }
            let mod_bits = B * mn as u32;
            for exp_bits in [1, 2, 17, max_exp_bits] {
              assert!(
                pow_mod_need(n, exp_bits, mod_bits, 0, cap, THRESHOLDS) <= pm_bound,
                "pow_mod odd need n={n} mn={mn} exp_bits={exp_bits}"
              );
              if mod_bits >= 2 {
                assert!(
                  pow_mod_need(n, exp_bits, mod_bits, mod_bits - 1, cap, THRESHOLDS) <= pm_bound,
                  "pow_mod 2^t need n={n} mn={mn}"
                );
              }
              if mod_bits >= 3 {
                for t_bits in [1, (mod_bits / 2).max(1), mod_bits - 2] {
                  assert!(
                    pow_mod_need(n, exp_bits, mod_bits, t_bits, cap, THRESHOLDS) <= pm_bound,
                    "pow_mod even need n={n} mn={mn} t_bits={t_bits}"
                  );
                }
              }
            }
          }
        }
      }
      if !cfg!(miri) {
        let mut wide_ns: Vec<usize> = if bigint::tier().is_full() {
          (1024..=8192).step_by(37).collect()
        } else {
          vec![1024, 2048, 4096, 8192]
        };
        wide_ns.extend([282, 283, 328, 329, 565, 566, 657, 658]);
        wide_ns.sort_unstable();
        wide_ns.dedup();
        for n in wide_ns {
          let mm_bound = mul_mod_bound(n, THRESHOLDS);
          let am_bound = add_mod_bound(n, THRESHOLDS);
          let nm_bound = neg_mod_bound(n, THRESHOLDS);
          let im_bound = inv_mod_bound(n, THRESHOLDS);
          let pm_bound = pow_mod_bound(n, THRESHOLDS);
          assert!(mm_bound <= mul_mod_arrays(n).saturating_mul(n));
          assert!(am_bound <= add_mod_arrays(n).saturating_mul(n));
          assert!(nm_bound <= neg_mod_arrays(n).saturating_mul(n));
          assert!(im_bound <= inv_mod_arrays(n).saturating_mul(n));
          assert!(pm_bound <= pow_mod_arrays(n).saturating_mul(n));
          let cap = table_arrays(n).saturating_mul(n);
          let max_exp_bits = B.saturating_mul(n as u32);
          for mn in [1, n / 2, n - THRESHOLDS.division_halves, n] {
            assert!(mul_mod_need(n, n, mn, THRESHOLDS) <= mm_bound);
            let rem_n = rem_slice_need(n, mn, THRESHOLDS);
            assert!(rem_n <= nm_bound);
            if mn >= 2 {
              assert!(mn + rem_n <= am_bound);
            }
            assert!(inv_mod_need(n, mn, THRESHOLDS) <= im_bound);
            let mod_bits = B * mn as u32;
            assert!(pow_mod_need(n, max_exp_bits, mod_bits, 0, cap, THRESHOLDS) <= pm_bound);
            if mod_bits >= 3 {
              let half_t = (mod_bits / 2).max(1);
              assert!(pow_mod_need(n, max_exp_bits, mod_bits, half_t, cap, THRESHOLDS) <= pm_bound);
            }
          }
        }
      }
    }

    /// Checks `window_bits`, `window_width`, `table_arrays_for`, `heap_window` across stack and
    /// heap budgets (`0`, `1 KiB`, `64 KiB`, small caps, and `N = 0`), and `window_step` squaring
    /// and lookup counts.
    #[test]
    fn window_steps() {
      assert_eq!(window_bits(0), 1);
      assert_eq!(window_bits(7), 1);
      assert_eq!(window_bits(8), 2);
      assert_eq!(window_bits(25), 2);
      assert_eq!(window_bits(26), 3);
      assert_eq!(window_bits(81), 3);
      assert_eq!(window_bits(82), 4);
      assert_eq!(window_bits(241), 4);
      assert_eq!(window_bits(242), 5);
      assert_eq!(window_bits(673), 5);
      assert_eq!(window_bits(674), 6);
      assert_eq!(window_bits(1793), 6);
      assert_eq!(window_bits(1794), 7);
      assert_eq!(window_bits(4609), 7);
      assert_eq!(window_bits(4610), 8);
      assert_eq!(window_bits(11_521), 8);
      assert_eq!(window_bits(11_522), 9);
      assert_eq!(window_bits(28_161), 9);
      assert_eq!(window_bits(28_162), 10);
      assert_eq!(window_bits(65_536), 10);

      assert_eq!(window_width(65_536, 1), 1);
      assert_eq!(window_width(65_536, 2), 2);
      assert_eq!(window_width(65_536, 8), 4);
      assert_eq!(window_width(65_536, 64), 7);
      assert_eq!(window_width(65_536, 128), 8);
      assert_eq!(window_width(65_536, 512), 10);

      // `N = 0` always yields `K = 1` without dividing by zero.
      assert_eq!(table_arrays_for(0, 0), 1);
      assert_eq!(table_arrays_for(0, 1024), 1);
      assert_eq!(table_arrays(0), 1);

      // Under 1 KiB and 64 KiB budgets, check the expected entries across widths for 64-bit limbs.
      if B == 64 {
        assert_eq!(table_arrays_for(4, 1024), 16);
        assert_eq!(table_arrays_for(16, 1024), 8);
        assert_eq!(table_arrays_for(32, 1024), 4);
        assert_eq!(table_arrays_for(64, 1024), 2);
        assert_eq!(table_arrays_for(128, 1024), 1);

        // At 4096 bits (`64` limbs = 512 bytes) under 1 KiB (`16 KiB` = 32 entries -> w = 6).
        assert_eq!(heap_window(4096, 64, 1024), 6);
        // Small byte budgets cap `heap_window` down to `1`.
        assert_eq!(heap_window(4096, 64, 0), 1);
        assert_eq!(heap_window(4096, 64, 32), 1);
        assert_eq!(heap_window(4096, 64, 64), 2);

        #[cfg(not(target_pointer_width = "16"))]
        {
          assert_eq!(table_arrays_for(0, 65_536), 1);
          assert_eq!(table_arrays_for(4, 65_536), 16);
          assert_eq!(table_arrays_for(16, 65_536), 32);
          assert_eq!(table_arrays_for(32, 65_536), 64);
          assert_eq!(table_arrays_for(64, 65_536), 64);
          assert_eq!(table_arrays_for(128, 65_536), 64);
          assert_eq!(table_arrays_for(256, 65_536), 32);
          assert_eq!(table_arrays_for(512, 65_536), 16);
          assert_eq!(table_arrays_for(1024, 65_536), 8);

          // Heap windows (capped at `16 * budget` bytes):
          // At 4096 bits (`64` limbs = 512 bytes) under 64 KiB (`1 MiB` heap cap = 2048 entries):
          // exponents of 17, 256, and 4096 bits get windows 2, 5, and 7.
          assert_eq!(heap_window(17, 64, 65_536), 2);
          assert_eq!(heap_window(256, 64, 65_536), 5);
          assert_eq!(heap_window(4096, 64, 65_536), 7);
          // At 65536 bits (`1024` limbs = 8 KiB) under 64 KiB (`1 MiB` = 128 entries -> w = 8).
          assert_eq!(heap_window(65_536, 1024, 65_536), 8);
          // At 32768 bits (`512` limbs = 4 KiB) under 64 KiB (`1 MiB` = 256 entries -> w = 9).
          assert_eq!(heap_window(32_768, 512, 65_536), 9);
        }
      }

      assert_eq!(heap_window(4096, 0, 1024), 1);

      // Hand-check `window_step` over `0b1011_0001 = 0xb1` (8 bits) with `window = 3`:
      // Step 1 from top=8: window `101` (5 -> entry 2), 3 bits consumed, next top=5.
      // Step 2 from top=5: bit 4 is `1`, bits 4..2 = `100` -> trims 2 zeros to `1` (entry 0),
      //   1 squaring, next top=4.
      // Step 3 from top=4: 3 zero bits (`000`) + bit 0 `1` -> 4 squarings, entry 0, next top=0.
      let sample: [Limb; 2] = from_u128(0xb1);
      assert_eq!(window_step(&sample, 8, 3), (3, Some(2), 5));
      assert_eq!(window_step(&sample, 5, 3), (1, Some(0), 4));
      assert_eq!(window_step(&sample, 4, 3), (4, Some(0), 0));

      let high_zero: [Limb; 2] = from_u128(0b0100);
      assert_eq!(window_step(&high_zero, 4, 3), (2, Some(0), 2));
      assert_eq!(window_step(&high_zero, 2, 3), (2, None, 0));
    }

    /// Checks `pow_mod`, `pow_mod_at(..., Work::Heap)`, and `pow_mod_in` on exact-need
    /// `Limb::MAX`-filled and zero-filled slices across lowered thresholds (forcing Karatsuba,
    /// whole-inverse `redc_n`, rows, pure powers of two, and composite even CRT at `1..=4` limbs).
    fn check_powers_at<const N: usize>(seed: u64) {
      let mut rng = Rng(seed);
      let zero = [0; N];
      let one_val = one::<N>();
      let max_val = [Limb::MAX; N];
      assert_eq!(pow_mod(&one_val, &one_val, &zero), None);
      assert_eq!(
        pow_mod_at(&one_val, &one_val, &zero, crate::layout::Work::Heap),
        None
      );

      let t_karatsuba_whole = Thresholds {
        karatsuba: 2,
        square_karatsuba: 2,
        low_product: 2,
        whole_inverse: 2,
        ..THRESHOLDS
      };
      let t_whole_1 = Thresholds {
        karatsuba: 2,
        square_karatsuba: 2,
        low_product: 2,
        whole_inverse: 1,
        ..THRESHOLDS
      };
      let threshold_sets = [THRESHOLDS, LOWERED[0], t_karatsuba_whole, t_whole_1];

      let mut moduli = vec![one_val, max_val];
      if Limb::MAX >= 2 {
        for small in [2u128, 3, 4, 6, 8, 12, 15, 24] {
          if let Some(m) = bigint::to_limbs_of::<Limb, N>(&BigInt::from(small), false) {
            moduli.push(m);
          }
        }
      }
      // Pure powers of two `2^t` across limb boundaries, and composite `odd * 2^t`.
      for t_bits in [1, B / 2, B - 1, B, B + 1, (B * N as u32).saturating_sub(1)] {
        if t_bits >= 1 && t_bits < B * N as u32 {
          moduli.push(pow2::<N>(t_bits));
          let mut comp = pow2::<N>(t_bits);
          if t_bits + 2 < B * N as u32 {
            // `3 * 2^t_bits`
            let p1 = pow2::<N>(t_bits + 1);
            comp = overflowing_add(&comp, &p1).0;
            moduli.push(comp);
          }
        }
      }
      let draws = if cfg!(miri) { 2 } else { 4 };
      for len in 1..=N {
        for _ in 0..draws {
          let mut odd_m = rng.significant::<N>(len);
          odd_m[0] |= 1;
          moduli.push(odd_m);
          let even_m = rng.significant::<N>(len);
          moduli.push(even_m);
        }
      }

      let mut bases = vec![zero, one_val, max_val];
      if Limb::MAX >= 2 {
        for small in [2u128, 3, 4, 6, 8, 12] {
          if let Some(b) = bigint::to_limbs_of::<Limb, N>(&BigInt::from(small), false) {
            bases.push(b);
          }
        }
      }
      for len in 1..=N {
        bases.push(rng.significant::<N>(len));
      }

      let mut exps = vec![zero, one_val, max_val];
      for small in [2u128, 3, 4, 5, 7, 8, 9, 15, 16, 17, 31, 65, 257] {
        if let Some(e) = bigint::to_limbs_of::<Limb, N>(&BigInt::from(small), false) {
          exps.push(e);
        }
      }
      for len in 1..=N {
        exps.push(rng.significant::<N>(len));
      }

      for m in &moduli {
        let big_m = bigint::from_limbs(m, false);
        let mn = significant_limbs(m);
        let mod_bits = bit_length(&m[..mn]);
        let t_bits = lowest_one(m).unwrap_or(0);
        for b in &bases {
          let big_b = bigint::from_limbs(b, false);
          let bn = significant_limbs(b);
          for e in &exps {
            let big_e = bigint::from_limbs(e, false);
            let en = significant_limbs(e);
            let exp_bits = bit_length(&e[..en]);

            let expected = big_b.modpow(&big_e, &big_m);
            let got = pow_mod(b, e, m).expect("nonzero modulus");
            assert_eq!(pow_mod_at(b, e, m, crate::layout::Work::Heap), Some(got));
            assert_eq!(
              bigint::from_limbs(&got, false),
              expected,
              "pow_mod N={N} b={big_b} e={big_e} m={big_m}"
            );

            if bn >= 1 && exp_bits >= 1 && mod_bits >= 2 && !is_one(b) {
              for t in threshold_sets {
                for cap in [1, 2 * N, table_arrays(N) * N] {
                  let need = pow_mod_need(bn, exp_bits, mod_bits, t_bits, cap, t);
                  for fill in [Limb::MAX, 0] {
                    let mut work = vec![fill; need];
                    let got_in = pow_mod_in(b, e, m, cap, &mut work, t);
                    assert_eq!(
                      got_in, got,
                      "pow_mod_in N={N} cap={cap} b={big_b} e={big_e} m={big_m}"
                    );
                  }
                }
              }
            }
          }
        }
      }
    }

    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn powers_with_lowered_thresholds() {
      let empty: [Limb; 0] = [];
      assert_eq!(pow_mod(&empty, &empty, &empty), None);
      assert_eq!(
        pow_mod_at(&empty, &empty, &empty, crate::layout::Work::Heap),
        None
      );

      check_powers_at::<1>(0x4820_0301);
      check_powers_at::<2>(0x4820_0302);
      if !cfg!(miri) {
        check_powers_at::<3>(0x4820_0303);
        check_powers_at::<4>(0x4820_0304);
      }
    }

    /// Regression checks for exact-need `Limb::MAX`-filled working slices when trimmed
    /// intermediate products, dividends, or cosequences cross non-monotone algorithm thresholds.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn trimmed_intermediate_working_space() {
      // 1. `inv_mod_in` when Lehmer's 128-bit prefix simulation takes zero steps and falls back to
      // multi-limb division and cosequence multiplication under `LOWERED[0]`.
      let val5: [Limb; 5] = [1, 0, 1, 0, 0];
      let mod5: [Limb; 5] = [1, 0, 1, 0, 1];
      let need5 = inv_mod_need(3, 5, LOWERED[0]);
      let mut work5 = vec![Limb::MAX; need5];
      let got5 = inv_mod_in(&val5, &mod5, &mut work5, LOWERED[0]);
      let exp5 = bigint::from_limbs(&val5, false).modinv(&bigint::from_limbs(&mod5, false));
      assert_eq!(got5.map(|v| bigint::from_limbs(&v, false)), exp5);

      let mut val17: [Limb; 17] = [0; 17];
      val17[0] = 1;
      val17[8] = 1;
      let mut mod17: [Limb; 17] = [0; 17];
      mod17[0] = 1;
      mod17[8] = 1;
      mod17[16] = 1;
      let need17 = inv_mod_need(9, 17, LOWERED[0]);
      let mut work17 = vec![Limb::MAX; need17];
      let got17 = inv_mod_in(&val17, &mod17, &mut work17, LOWERED[0]);
      let exp17 = bigint::from_limbs(&val17, false).modinv(&bigint::from_limbs(&mod17, false));
      assert_eq!(got17.map(|v| bigint::from_limbs(&v, false)), exp17);

      // 2. `mul_mod_in` at `N = 20` where `pn = 40` trims to `pn_sig = 39`, which touches more
      // division-by-halves scratch under `LOWERED[0]` than `pn = 40`.
      let lhs20 = boundary::<20>(19);
      let rhs20 = boundary::<20>(19);
      let mut mod20 = boundary::<20>(19);
      mod20[0] = 1;
      let need20 = mul_mod_need(20, 20, 20, LOWERED[0]);
      let mut work20 = vec![Limb::MAX; need20];
      let got20 = mul_mod_in(&lhs20, &rhs20, &mod20, &mut work20, LOWERED[0]);
      let exp20 = (bigint::from_limbs(&lhs20, false) * bigint::from_limbs(&rhs20, false))
        % bigint::from_limbs(&mod20, false);
      assert_eq!(bigint::from_limbs(&got20, false), exp20);

      // 3. `pow_mod_in` CRT recombination when `x_buf` trims below `len_two` (`n_odd = 3,
      // len_two = 4, xn = 3` at `N = 7` under `LOWERED[0]`, and `n_odd = 5, len_two = 7, xn = 6`
      // at `N = 12` under `LOWERED[2]`).
      let base7: [Limb; 7] = [0, 1, 0, 0, 0, 0, 0];
      let exp7: [Limb; 7] = [5, 0, 0, 0, 0, 0, 0];
      let mod7: [Limb; 7] = [0, 0, 0, 2, 0, 0, 1];
      let need7 = pow_mod_need(2, 3, 6 * B + 1, 3 * B + 1, 1, LOWERED[0]);
      let mut work7 = vec![Limb::MAX; need7];
      let got7 = pow_mod_in(&base7, &exp7, &mod7, 1, &mut work7, LOWERED[0]);
      let exp_pow7 = bigint::from_limbs(&base7, false).modpow(
        &bigint::from_limbs(&exp7, false),
        &bigint::from_limbs(&mod7, false),
      );
      assert_eq!(bigint::from_limbs(&got7, false), exp_pow7);

      let base12: [Limb; 12] = [0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0];
      let exp12: [Limb; 12] = [5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
      let mod12: [Limb; 12] = [0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1];
      let need12 = pow_mod_need(3, 3, 11 * B + 1, 6 * B + 1, 1, LOWERED[2]);
      let mut work12 = vec![Limb::MAX; need12];
      let got12 = pow_mod_in(&base12, &exp12, &mod12, 1, &mut work12, LOWERED[2]);
      let exp_pow12 = bigint::from_limbs(&base12, false).modpow(
        &bigint::from_limbs(&exp12, false),
        &bigint::from_limbs(&mod12, false),
      );
      assert_eq!(bigint::from_limbs(&got12, false), exp_pow12);
    }

    #[test]
    fn parse_magnitude_skips_underscores_only_when_enabled() {
      use core::num::IntErrorKind;

      fn kind<T>(res: Result<T, core::num::ParseIntError>) -> Result<T, IntErrorKind> {
        res.map_err(|err| *err.kind())
      }

      // Zero limbs (`N = 0`) and zero-bit limits (`limit = 0`), single and multiple chunks.
      assert_eq!(parse_magnitude::<0, true>(b"_0_0__", 10, 0, false, false), Ok([]));
      assert_eq!(
        parse_magnitude::<0, true>(b"0000_0000_0000_0000_0000_0000_0000", 10, 0, false, false),
        Ok([])
      );
      assert_eq!(
        kind(parse_magnitude::<0, false>(b"_0", 10, 0, false, false)),
        Err(IntErrorKind::InvalidDigit)
      );
      assert_eq!(
        kind(parse_magnitude::<0, true>(b"_1_", 10, 0, false, false)),
        Err(IntErrorKind::PosOverflow)
      );
      assert_eq!(
        kind(parse_magnitude::<0, true>(b"_1_", 10, 0, false, true)),
        Err(IntErrorKind::NegOverflow)
      );
      assert_eq!(
        kind(parse_magnitude::<0, true>(
          b"0000_0000_0000_0000_0001_0000_0000",
          10,
          0,
          false,
          false,
        )),
        Err(IntErrorKind::PosOverflow)
      );

      // `limit = 0` with `power = true` corresponds to 1 signed bit (`|MIN| = 2^0 = 1`).
      assert_eq!(parse_magnitude::<1, true>(b"_1_", 2, 0, true, true), Ok([1]));
      assert_eq!(
        kind(parse_magnitude::<1, true>(b"_10_", 2, 0, true, true)),
        Err(IntErrorKind::NegOverflow)
      );
      assert_eq!(
        kind(parse_magnitude::<1, true>(b"_1_", 2, 0, false, false)),
        Err(IntErrorKind::PosOverflow)
      );

      // Parity across radixes 2, 8, 10 and 16 with leading, repeated, trailing and multi-chunk `_`.
      let cases: &[(u32, &[u8], &[u8])] = &[
        (2, b"_1010_0101__1111_", b"101001011111"),
        (
          2,
          b"_1_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_1_",
          b"100000000000000000000000000000000000000000000000000000000000000001",
        ),
        (8, b"_77_00__12_", b"770012"),
        (10, b"1_000__000_", b"1000000"),
        (10, b"_12_345_678_901_234_567_890_123_", b"12345678901234567890123"),
        (16, b"_ff__00_aB_cD_", b"ff00aBcD"),
        (16, b"_1_2345_6789_abcd_ef01_2345_", b"123456789abcdef012345"),
      ];
      let full = 3 * B;
      for &(radix, separated, plain) in cases {
        for &(limit, power, negative) in &[
          (0, false, false),
          (1, false, false),
          (B - 1, false, false),
          (B - 1, true, true),
          (full - 1, true, true),
          (full, false, false),
        ] {
          assert_eq!(
            kind(parse_magnitude::<3, true>(separated, radix, limit, power, negative)),
            kind(parse_magnitude::<3, false>(plain, radix, limit, power, negative)),
            "radix {radix}, limit {limit}, power {power}"
          );
        }
        assert_eq!(
          kind(parse_magnitude::<3, false>(separated, radix, full, false, false)),
          Err(IntErrorKind::InvalidDigit)
        );
      }

      // Full-width signed `|MIN| = 2^(3 * B - 1)` in hex/binary, and `|MIN| + 1` overflowing.
      let mut min_bin = vec![b'_', b'1'];
      for _ in 0..full - 1 {
        min_bin.push(b'_');
        min_bin.push(b'0');
      }
      assert_eq!(
        parse_magnitude::<3, true>(&min_bin, 2, full - 1, true, true),
        Ok(pow2::<3>(full - 1))
      );
      let mut past_min = min_bin;
      *past_min.last_mut().expect("at least one bit") = b'1';
      assert_eq!(
        kind(parse_magnitude::<3, true>(&past_min, 2, full - 1, true, true)),
        Err(IntErrorKind::NegOverflow)
      );

      // Invalid byte after `_` vs overflow before an invalid byte.
      assert_eq!(
        kind(parse_magnitude::<3, true>(b"1_0z", 10, full, false, false)),
        Err(IntErrorKind::InvalidDigit)
      );
      assert_eq!(
        kind(parse_magnitude::<1, true>(b"999_999z", 10, 4, false, false)),
        Err(IntErrorKind::PosOverflow)
      );
    }
  };
  (signed unsigned: $unsigned:ident) => {
    use core::cmp::Ordering;
    use std::{string::ToString, vec, vec::Vec};

    use num_bigint::BigInt;

    use super::*;
    use crate::bigint;

    /// The number of bits of a limb.
    const B: u32 = Limb::BITS;

    /// The limb with only its top bit set.
    const HIGH: Limb = 1 << (B - 1);

    /// The number of bits of the widest values that the tests of digits write: 4096, or under Miri,
    /// which divides many narrow limbs slowly, 512 for limbs narrower than 32 bits.
    const WIDEST: u32 = if B < 32 && cfg!(miri) { 512 } else { 4096 };

    /// `MIN`, with only the sign bit set.
    fn min<const N: usize>() -> [Limb; N] {
      let mut min = [0; N];
      min[N - 1] = HIGH;
      min
    }

    /// `MAX`, with every bit but the sign bit set.
    fn max<const N: usize>() -> [Limb; N] {
      let mut max = [Limb::MAX; N];
      max[N - 1] = HIGH - 1;
      max
    }

    fn sign_transitions<const N: usize>() {
      let one = {
        let mut one = [0; N];
        one[0] = 1;
        one
      };
      let minus_one = [Limb::MAX; N];
      // The top limb's sign bit flips exactly at `MAX + 1` and `MIN - 1`.
      assert!(!is_negative(&max::<N>()) && is_negative(&min::<N>()));
      assert_eq!(checked_add(&max::<N>(), &one), None);
      assert_eq!(checked_sub(&min::<N>(), &one), None);
      assert_eq!(checked_add(&min::<N>(), &minus_one), None);
      assert_eq!(checked_sub(&max::<N>(), &minus_one), None);
      assert_eq!(checked_add(&minus_one, &one), Some([0; N]));
      assert_eq!(checked_add(&max::<N>(), &min::<N>()), Some(minus_one));
      assert_eq!(checked_sub(&min::<N>(), &min::<N>()), Some([0; N]));
      assert_eq!(
        checked_sub(&[0; N], &max::<N>()),
        Some({
          let mut negated = min::<N>();
          negated[0] = 1;
          negated
        })
      );
      assert_eq!(checked_sub(&[0; N], &min::<N>()), None);

      // Numeric order, where the unsigned order of the limbs puts the negative values on top.
      assert_eq!(cmp(&min::<N>(), &minus_one), Ordering::Less);
      assert_eq!(cmp(&minus_one, &[0; N]), Ordering::Less);
      assert_eq!(cmp(&[0; N], &one), Ordering::Less);
      assert_eq!(cmp(&one, &max::<N>()), Ordering::Less);
      assert_eq!(cmp(&minus_one, &max::<N>()), Ordering::Less);
      assert_eq!(
        super::$unsigned::cmp(&minus_one, &max::<N>()),
        Ordering::Greater
      );

      // `MIN` has no negation, but its magnitude is unsigned.
      assert_eq!(unsigned_abs(&min::<N>()), min::<N>());
      assert_eq!(neg(&max::<N>()), {
        let mut negated = min::<N>();
        negated[0] = 1;
        negated
      });
      assert_eq!(abs(&minus_one), one);

      // Scaling reaches the limits on both sides, and one step beyond them fails; the magnitude
      // of `MIN` itself scales by `10^0`.
      assert_eq!(checked_mul_pow10(&min::<N>(), 0), Some(min::<N>()));
      assert_eq!(mul_pow10(&min::<N>(), 0), min::<N>());
      for limit in [min::<N>(), max::<N>()] {
        let limit = bigint::from_limbs(&limit, true);
        let inside = &limit / 10u8;
        let outside = if limit < BigInt::ZERO {
          &inside - 1u8
        } else {
          &inside + 1u8
        };
        let scaled = bigint::to_limbs_of::<Limb, N>(&(&inside * 10u8), true);
        assert!(scaled.is_some());
        let inside = bigint::to_limbs_of::<Limb, N>(&inside, true).expect("fits");
        let outside = bigint::to_limbs_of::<Limb, N>(&outside, true).expect("fits");
        assert_eq!(checked_mul_pow10(&inside, 1), scaled);
        assert_eq!(checked_mul_pow10(&outside, 1), None);
      }
    }

    #[test]
    fn sign_transitions_of_the_top_limb() {
      sign_transitions::<3>();
      sign_transitions::<4>();
      sign_transitions::<5>();
      sign_transitions::<6>();
      sign_transitions::<7>();
      sign_transitions::<8>();
    }

    fn digits_of_min_and_max<const N: usize>() {
      for value in [min::<N>(), max::<N>(), [Limb::MAX; N], [0; N]] {
        let expected = bigint::from_limbs(&value, true).magnitude().to_string();
        // `DIGITS_PER_LIMB * N` bytes of the lower layer hold the digits of any `N` limbs.
        let mut buf = vec![0xff; crate::int::unsigned::$unsigned::DIGITS_PER_LIMB * N];
        let start = write_digits_into(&value, &mut buf);
        assert_eq!(&buf[start..], expected.as_bytes());
        let mut buf = vec![0xff; crate::int::unsigned::$unsigned::DIGITS_PER_LIMB * N];
        let start =
          crate::int::unsigned::$unsigned::write_digits_into(&unsigned_abs(&value), &mut buf);
        assert_eq!(&buf[start..], expected.as_bytes());
      }
    }

    #[test]
    fn digits_of_zero_min_and_max() {
      digits_of_min_and_max::<3>();
      digits_of_min_and_max::<4>();
      digits_of_min_and_max::<5>();
      digits_of_min_and_max::<6>();
      digits_of_min_and_max::<7>();
      digits_of_min_and_max::<8>();
      // The 154 digits of `|MIN|` of 512 bits leave the first of 155 bytes.
      let smallest = min::<{ 512 / B as usize }>();
      let mut buf = [0; 155];
      assert_eq!(write_digits_into(&smallest, &mut buf), 1);
      let expected = bigint::from_limbs(&smallest, true).magnitude().to_string();
      assert_eq!(&buf[1..], expected.as_bytes());
    }

    /// Every conversion between two and three limbs of either sign, against `num-bigint`.
    #[test]
    fn conversions_between_signs_and_widths() {
      let mut values: Vec<BigInt> = vec![BigInt::ZERO, BigInt::from(1u8), BigInt::from(-1)];
      for bits in [B - 1, B, 2 * B - 1, 2 * B, 3 * B - 1, 3 * B] {
        let power = BigInt::from(1u8) << bits;
        values.extend([&power - 1u8, power.clone(), &power + 1u8]);
        values.extend([1u8 - &power, -&power, -&power - 1u8]);
      }
      for value in &values {
        let two_signed = bigint::to_limbs_of::<Limb, 2>(value, true);
        let two_unsigned = bigint::to_limbs_of::<Limb, 2>(value, false);
        let three_signed = bigint::to_limbs_of::<Limb, 3>(value, true);
        let three_unsigned = bigint::to_limbs_of::<Limb, 3>(value, false);

        if let Some(limbs) = two_signed {
          assert_eq!(checked_resize::<2, 3>(&limbs), three_signed);
          assert_eq!(resize::<2, 3>(&limbs), three_signed.expect("wider"));
          assert_eq!(checked_to_unsigned::<2, 3>(&limbs), three_unsigned);
          assert_eq!(checked_to_unsigned::<2, 2>(&limbs), two_unsigned);
        }
        if let Some(limbs) = three_signed {
          assert_eq!(checked_resize::<3, 2>(&limbs), two_signed);
          assert_eq!(checked_to_unsigned::<3, 2>(&limbs), two_unsigned);
          if let Some(narrow) = two_signed {
            assert_eq!(resize::<3, 2>(&limbs), narrow);
          }
        }
        if let Some(limbs) = two_unsigned {
          assert_eq!(checked_from_unsigned::<2, 3>(&limbs), three_signed);
          assert_eq!(checked_from_unsigned::<2, 2>(&limbs), two_signed);
        }
        if let Some(limbs) = three_unsigned {
          assert_eq!(checked_from_unsigned::<3, 2>(&limbs), two_signed);
          assert_eq!(checked_from_unsigned::<3, 3>(&limbs), three_signed);
        }
      }
    }

    /// The value `value`, which must fit `N` limbs.
    fn limbs<const N: usize>(value: i64) -> [Limb; N] {
      bigint::to_limbs_of(&BigInt::from(value), true).expect("fits")
    }

    fn division_with_min<const N: usize>() {
      let min = min::<N>();
      let one = limbs::<N>(1);
      let mut half_min = [0; N];
      half_min[N - 1] = HIGH | HIGH >> 1;
      assert_eq!(div_rem(&min, &one), (min, [0; N]));
      assert_eq!(div_rem(&min, &limbs(2)), (half_min, [0; N]));
      assert_eq!(div_rem(&min, &min), (one, [0; N]));
      // `2^(B * N - 1) = 2 (mod 3)`, an odd power of two, so the remainder is `-2`.
      let (quotient, remainder) = div_rem(&min, &limbs(3));
      assert_eq!(remainder, limbs(-2));
      assert_eq!(
        bigint::from_limbs(&quotient, true),
        bigint::min(B * N as u32, true) / 3
      );
      let min_plus_one =
        bigint::to_limbs_of(&(bigint::min(B * N as u32, true) + 1u8), true).expect("fits");
      assert_eq!(div_rem(&min_plus_one, &limbs(-1)), (max::<N>(), [0; N]));
      assert_eq!(div_rem(&limbs::<N>(-7), &limbs(2)), (limbs(-3), limbs(-1)));
      assert_eq!(div_rem(&limbs::<N>(7), &limbs(-2)), (limbs(-3), limbs(1)));
      assert_eq!(div_rem(&limbs::<N>(-7), &limbs(-2)), (limbs(3), limbs(-1)));
    }

    #[test]
    fn division_with_min_for_every_width() {
      division_with_min::<1>();
      division_with_min::<2>();
      division_with_min::<3>();
      division_with_min::<4>();
      division_with_min::<5>();
      division_with_min::<6>();
      division_with_min::<7>();
      division_with_min::<8>();
    }

    /// A deterministic xorshift generator, so that a failure replays from the seed.
    struct Rng(u64);

    impl Rng {
      fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
      }

      /// A random limb: one draw, or two for a limb of more than 64 bits, the high half first.
      fn limb(&mut self) -> Limb {
        if B > 64 {
          ((self.next() as u128) << 64 | self.next() as u128) as Limb
        } else {
          self.next() as Limb
        }
      }

      /// A value of either sign whose magnitude has a random number of significant limbs.
      fn signed<const N: usize>(&mut self) -> [Limb; N] {
        let mut magnitude = [0; N];
        let count = (self.next() % N as u64) as usize + 1;
        for limb in &mut magnitude[..count] {
          *limb = self.limb();
        }
        magnitude[count - 1] >>= self.next() % u64::from(B);
        magnitude[N - 1] &= Limb::MAX >> 1;
        if self.next().is_multiple_of(2) {
          magnitude
        } else {
          neg(&magnitude)
        }
      }
    }

    fn division_against_big_integers<const N: usize>() {
      let mut rng = Rng(0x0dd_ba11 ^ N as u64);
      let count = if cfg!(miri) { 8 } else { 2000 };
      for _ in 0..count {
        let (a, b) = (rng.signed::<N>(), rng.signed::<N>());
        if is_zero(&b) {
          continue;
        }
        let (quotient, remainder) = div_rem(&a, &b);
        let (big_a, big_b) = (bigint::from_limbs(&a, true), bigint::from_limbs(&b, true));
        // `num-bigint` rounds toward zero, as `/` and `%` do.
        assert_eq!(bigint::from_limbs(&quotient, true), &big_a / &big_b);
        assert_eq!(bigint::from_limbs(&remainder, true), &big_a % &big_b);
      }
    }

    #[test]
    fn division_against_big_integers_for_every_width() {
      division_against_big_integers::<3>();
      division_against_big_integers::<4>();
      division_against_big_integers::<8>();
    }

    /// Checks `exact_quotient_bits` against `num-bigint` at each width of `widths::<N>()` but zero
    /// bits, on dividends built as the product of a quotient `q` and a divisor `d`, both within the
    /// range of the width with their product, and sign-extended to `N` limbs, so that `q` is the
    /// exact quotient. The divisors are 1, -1, 3, -3, `-2^k` for a few `k` below the width, the
    /// width's `MIN` and seeded draws; for each divisor the quotients are 0, 1, -1, the largest and
    /// the smallest whose product is within the range, and seeded draws between them. So the
    /// width's `MIN` by -1 is no pair: its quotient is outside the range. At one bit the only pair
    /// is `0 / -1`. A dividend that the divisor does not divide gives a value within the range. At
    /// the full width and at three bits less, the edges by name: `MIN / 1`, `MIN / MIN`, `-1 / -1`
    /// and `0 / d`, and `MIN / -1`, which wraps to `MIN`; and at zero bits, zero by zero is zero.
    fn exact_quotients<const N: usize>() {
      let mut rng = Rng(0x3d4a_9e21 ^ N as u64);
      let draws = if cfg!(miri) { 1 } else { 2 };
      let to_limbs = |value: &BigInt| bigint::to_limbs_of::<Limb, N>(value, true).expect("fits");
      let quotient_of = |x: &BigInt, d: &BigInt, bits: u32| {
        bigint::from_limbs(&exact_quotient_bits(&to_limbs(x), &to_limbs(d), bits), true)
      };
      let one = BigInt::from(1u8);
      let minus_one = -&one;
      for bits in widths::<N>().into_iter().filter(|&bits| bits > 0) {
        let (min, max) = (bigint::min(bits, true), bigint::max(bits, true));
        let within = |value: &BigInt| min <= *value && *value <= max;
        let mut divisors = vec![
          one.clone(),
          minus_one.clone(),
          BigInt::from(3u8),
          BigInt::from(-3),
          min.clone(),
        ];
        for k in [1, B - 1, B, B + 1, bits / 2, bits.saturating_sub(2)] {
          if (1..bits).contains(&k) {
            divisors.push(-(&one << k));
          }
        }
        for _ in 0..draws {
          divisors.push(bigint::wrap(
            &bigint::from_limbs(&rng.signed::<N>(), true),
            bits,
            &min,
          ));
        }
        divisors.retain(|d| within(d) && *d != BigInt::ZERO);
        for d in &divisors {
          // The quotients whose product with `d` is in range form an interval, which holds zero.
          let (largest, smallest) = if *d > BigInt::ZERO {
            (bigint::div_floor(&max, d), bigint::div_ceil(&min, d))
          } else {
            (bigint::div_floor(&min, d), bigint::div_ceil(&max, d))
          };
          let (largest, smallest) = (largest.min(max.clone()), smallest.max(min.clone()));
          let span = &largest - &smallest + 1u8;
          let mut quotients = vec![
            BigInt::ZERO,
            one.clone(),
            minus_one.clone(),
            largest,
            smallest.clone(),
          ];
          for _ in 0..draws {
            let draw = bigint::from_limbs(&rng.signed::<N>(), false);
            quotients.push(&smallest + bigint::div_rem_euclid(&draw, &span).1);
          }
          for q in &quotients {
            let product = q * d;
            if !within(q) || !within(&product) {
              continue;
            }
            assert_eq!(
              quotient_of(&product, d, bits),
              *q,
              "{product} / {d} in {bits} bits"
            );
            // A divisor of magnitude 2 or more divides neither neighbour of a multiple of it.
            if d.bits() > 1 {
              for x in [&product + 1u8, &product - 1u8] {
                if within(&x) {
                  let quotient = exact_quotient_bits(&to_limbs(&x), &to_limbs(d), bits);
                  assert!(fits_bits(&quotient, bits), "{x} / {d} in {bits} bits");
                }
              }
            }
          }
        }
      }
      for bits in [B * N as u32, B * N as u32 - 3] {
        let (min, max) = (bigint::min(bits, true), bigint::max(bits, true));
        assert_eq!(quotient_of(&min, &one, bits), min, "MIN / 1 in {bits} bits");
        assert_eq!(
          quotient_of(&min, &min, bits),
          one,
          "MIN / MIN in {bits} bits"
        );
        assert_eq!(
          quotient_of(&minus_one, &minus_one, bits),
          one,
          "-1 / -1 in {bits} bits"
        );
        for d in [&one, &minus_one, &min, &max] {
          assert_eq!(
            quotient_of(&BigInt::ZERO, d, bits),
            BigInt::ZERO,
            "0 / {d} in {bits} bits"
          );
        }
        // The magnitude `2^(bits - 1)` of the quotient wraps to `MIN`.
        assert_eq!(
          quotient_of(&min, &minus_one, bits),
          min,
          "MIN / -1 in {bits} bits"
        );
      }
      assert_eq!(exact_quotient_bits(&[0; N], &[0; N], 0), [0; N]);
    }

    /// `exact_quotient_bits` against `num-bigint` at one, two, three and eight limbs; with no limbs
    /// there is nothing to divide, and the quotient is no limbs.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn exact_quotient_inverts_the_multiplication() {
      exact_quotients::<1>();
      exact_quotients::<2>();
      exact_quotients::<3>();
      exact_quotients::<8>();
      assert!(exact_quotient_bits::<0>(&[], &[], 0).is_empty());
    }

    /// Checks `round_div(value, divisor, mode)` against rounding by distance.
    fn check_rounding<const N: usize>(value: &[Limb; N], divisor: &[Limb; N]) {
      let (big_value, big_divisor) = (
        bigint::from_limbs(value, true),
        bigint::from_limbs(divisor, true),
      );
      let truncated = &big_value / &big_divisor;
      for mode in bigint::MODES {
        let (rounded, remainder, away) = round_div(value, divisor, mode);
        let rounded = bigint::from_limbs(&rounded, true);
        assert_eq!(
          rounded,
          bigint::round(&big_value, &big_divisor, mode),
          "{big_value} / {big_divisor}, {mode:?}"
        );
        assert_eq!(
          bigint::from_limbs(&remainder, true),
          &big_value % &big_divisor
        );
        assert_eq!(away, rounded != truncated);
      }
    }

    fn rounding_division<const N: usize>() {
      // Values below the divisor in magnitude, whose quotient is zero, and ties of each parity.
      for value in [-9, -6, -5, -4, -1, 0, 1, 4, 5, 6, 9, -15, -25, 15, 25] {
        check_rounding(&limbs::<N>(value), &limbs(10));
      }
      check_rounding(&min::<N>(), &limbs(3));
      check_rounding(&max::<N>(), &limbs(2));
      let mut rng = Rng(0xfee1_600d ^ N as u64);
      let count = if cfg!(miri) { 4 } else { 600 };
      for _ in 0..count {
        let divisor = unsigned_abs(&rng.signed::<N>());
        if is_zero(&divisor) {
          continue;
        }
        check_rounding(&rng.signed::<N>(), &divisor);
      }
    }

    #[test]
    fn rounding_division_matches_rounding_by_distance() {
      rounding_division::<1>();
      rounding_division::<2>();
      rounding_division::<3>();
      rounding_division::<8>();
    }

    /// The widths at which the functions of a width are checked: 0, 1, `B - 1`, `B`, `B + 1`,
    /// `B * N - 1` and `B * N`, those that `N` limbs hold.
    fn widths<const N: usize>() -> Vec<u32> {
      let top = B * N as u32;
      let mut widths: Vec<u32> = [0, 1, B - 1, B, B + 1, top.saturating_sub(1), top]
        .into_iter()
        .filter(|&width| width <= top)
        .collect();
      widths.sort_unstable();
      widths.dedup();
      widths
    }

    fn widths_against_big_integers<const N: usize>() {
      // Above 4096 bits, which only limbs of more than 64 bits reach here, the values take no
      // path that narrower ones do not, and the time grows faster than the width.
      if B as usize * N > 4096 {
        return;
      }
      let widths = widths::<N>();
      let patterns = bigint::bit_patterns_of::<Limb, N>(&widths);
      let values: Vec<(BigInt, BigInt)> = patterns
        .iter()
        .map(|pattern| {
          (
            bigint::from_limbs(pattern, true),
            bigint::from_limbs(pattern, false),
          )
        })
        .collect();
      for &bits in &widths {
        let (min, max) = (bigint::min(bits, true), bigint::max(bits, true));
        assert_eq!(bigint::from_limbs(&max_of_bits::<N>(bits), true), max);
        assert_eq!(bigint::from_limbs(&min_of_bits::<N>(bits), true), min);
        assert_eq!(
          bigint::to_limbs_of(&max, true),
          Some(max_of_bits::<N>(bits))
        );
        assert_eq!(
          bigint::to_limbs_of(&min, true),
          Some(min_of_bits::<N>(bits))
        );
        let modulus = BigInt::from(1u8) << bits;
        for (pattern, (value, unsigned)) in patterns.iter().zip(&values) {
          assert_eq!(
            fits_bits(pattern, bits),
            min <= *value && *value <= max,
            "{pattern:x?} in {bits} bits"
          );
          // The two's complement integer in the low `bits` bits.
          let low = unsigned % &modulus;
          let expected = if low > max { low - &modulus } else { low };
          assert_eq!(
            bigint::from_limbs(&sign_extend(pattern, bits), true),
            expected,
            "{pattern:x?} from {bits} bits"
          );
        }
      }
    }

    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn widths_match_big_integers() {
      widths_against_big_integers::<0>();
      widths_against_big_integers::<1>();
      widths_against_big_integers::<2>();
      widths_against_big_integers::<3>();
      widths_against_big_integers::<4>();
      widths_against_big_integers::<8>();
      widths_against_big_integers::<16>();
      widths_against_big_integers::<64>();
    }

    /// Checks the arithmetic of each width of `N` limbs against `num-bigint`: the result wrapped
    /// to the width, the overflow flag, and that the result has the width.
    fn arithmetic_bits_against_big_integers<const N: usize>() {
      let mut rng = Rng(0x5167_5eed ^ N as u64);
      for bits in bigint::arithmetic_widths(B, N) {
        let (min, max) = (bigint::min(bits, true), bigint::max(bits, true));
        // No limbs hold only zero, from which nothing random is drawn.
        let samples = bigint::arithmetic_samples(bits, B, &min, &max, || match N {
          0 => BigInt::ZERO,
          _ => bigint::from_limbs(&rng.signed::<N>(), true),
        });
        let limbs: Vec<[Limb; N]> = samples
          .iter()
          .map(|value| bigint::to_limbs_of(value, true).expect("in range"))
          .collect();
        // `exact` is `lhs op rhs`, and `computed` its result in the layer.
        let check = |exact: BigInt, computed: ([Limb; N], bool), lhs: &BigInt, op, rhs: &BigInt| {
          let (result, overflow) = computed;
          assert_eq!(
            bigint::from_limbs(&result, true),
            bigint::wrap(&exact, bits, &min),
            "{lhs} {op} {rhs} in {bits} bits"
          );
          assert_eq!(
            overflow,
            exact < min || max < exact,
            "{lhs} {op} {rhs} in {bits} bits"
          );
          assert!(fits_bits(&result, bits), "{lhs} {op} {rhs} in {bits} bits");
        };
        let (zero, one) = (BigInt::ZERO, BigInt::from(1u8));
        for (a, limbs_a) in samples.iter().zip(&limbs) {
          assert_eq!(is_one(limbs_a), *a == one, "{a}");
          let sign = if *a < zero { -1 } else { i8::from(*a > zero) };
          assert_eq!(
            bigint::from_limbs(&signum(limbs_a), true),
            BigInt::from(sign),
            "{a}"
          );
          check(-a, overflowing_neg_bits(limbs_a, bits), &zero, '-', a);
          for (b, limbs_b) in samples.iter().zip(&limbs) {
            for (exact, op, computed) in [
              (a + b, '+', overflowing_add_bits(limbs_a, limbs_b, bits)),
              (a - b, '-', overflowing_sub_bits(limbs_a, limbs_b, bits)),
              (a * b, '*', overflowing_mul_bits(limbs_a, limbs_b, bits)),
            ] {
              check(exact, computed, a, op, b);
            }
          }
        }
      }
    }

    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn arithmetic_bits_match_big_integers() {
      arithmetic_bits_against_big_integers::<0>();
      arithmetic_bits_against_big_integers::<1>();
      arithmetic_bits_against_big_integers::<2>();
      arithmetic_bits_against_big_integers::<3>();
    }

    /// Asserts that `halves`, the low and the high half that the layer gives for `exact` at `bits`
    /// bits, are the remainder and the quotient of `exact` divided by `2^bits`, rounded down: the
    /// low half unsigned, of `bits` bits, and the high half in two's complement, within the range
    /// of `bits` bits.
    fn check_halves<const N: usize>(exact: &BigInt, halves: ([Limb; N], [Limb; N]), bits: u32) {
      let quotient = exact >> bits;
      let remainder = exact - (&quotient << bits);
      let (low, high) = halves;
      assert_eq!(
        (bigint::from_limbs(&low, false), bigint::from_limbs(&high, true)),
        (remainder, quotient),
        "{exact} in {bits} bits"
      );
      assert!(
        super::$unsigned::fits_bits(&low, bits) && fits_bits(&high, bits),
        "{exact} in {bits} bits"
      );
    }

    /// Checks `carrying_mul_bits` and `carrying_mul_add_bits` of each width of `N` limbs against
    /// `num-bigint`, at the signed operands of the arithmetic of a width: each pair `a` and `b`
    /// with the carry and the addend 0 and 0, the smallest value twice, the largest value twice,
    /// and `b` and `a`.
    fn carrying_products_against_big_integers<const N: usize>() {
      let mut rng = Rng(0x5167_c0de ^ N as u64);
      for bits in bigint::arithmetic_widths(B, N) {
        let (min, max) = (bigint::min(bits, true), bigint::max(bits, true));
        // No limbs hold only zero, from which nothing random is drawn.
        let samples = bigint::arithmetic_samples(bits, B, &min, &max, || match N {
          0 => BigInt::ZERO,
          _ => bigint::from_limbs(&rng.signed::<N>(), true),
        });
        let limbs: Vec<[Limb; N]> = samples
          .iter()
          .map(|value| bigint::to_limbs_of(value, true).expect("in range"))
          .collect();
        let zero = BigInt::ZERO;
        let (zeros, bottom, top) = ([0; N], min_of_bits::<N>(bits), max_of_bits::<N>(bits));
        for (a, x) in samples.iter().zip(&limbs) {
          for (b, y) in samples.iter().zip(&limbs) {
            for (c, z, d, w) in [
              (&zero, &zeros, &zero, &zeros),
              (&min, &bottom, &min, &bottom),
              (&max, &top, &max, &top),
              (b, y, a, x),
            ] {
              check_halves(&(a * b + c), carrying_mul_bits(x, y, z, bits), bits);
              check_halves(
                &(a * b + c + d),
                carrying_mul_add_bits(x, y, z, w, bits),
                bits,
              );
            }
          }
        }
      }
    }

    /// `carrying_mul_bits` and `carrying_mul_add_bits` against `num-bigint` at the widths and the
    /// signed operands of the arithmetic of a width, zero bits and one bit among them, at no limbs
    /// to three.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn carrying_products_match_big_integers() {
      carrying_products_against_big_integers::<0>();
      carrying_products_against_big_integers::<1>();
      carrying_products_against_big_integers::<2>();
      carrying_products_against_big_integers::<3>();
    }

    /// Checks the upper `widening_mul` at `N` limbs against `num-bigint`, for every pair of `MIN`,
    /// `MIN + 1`, -1, -2, 0, 1, `MAX`, a short negative value and four draws of [`Rng`].
    fn widening_products_by_magnitudes<const N: usize>() {
      let mut rng = Rng(0x519e_d201 ^ N as u64);
      let mut min_plus_one = min::<N>();
      min_plus_one[0] |= 1;
      let mut minus_two = [Limb::MAX; N];
      minus_two[0] -= 1;
      let mut one = [0; N];
      one[0] = 1;
      let mut short_mag = [0; N];
      short_mag[0] = (rng.limb() >> 1).max(1);
      let mut operands = vec![
        min::<N>(),
        min_plus_one,
        [Limb::MAX; N],
        minus_two,
        [0; N],
        one,
        max::<N>(),
        neg(&short_mag),
      ];
      operands.extend((0..4).map(|_| rng.signed::<N>()));
      for lhs in &operands {
        let a = bigint::from_limbs(lhs, true);
        for rhs in &operands {
          let b = bigint::from_limbs(rhs, true);
          let (low, high) = widening_mul(lhs, rhs);
          assert_eq!(
            bigint::from_limbs(&[low, high].concat(), true),
            &a * &b,
            "{a} * {b}"
          );
        }
      }
    }

    /// The upper `widening_mul` at one to four and eight limbs, and at no limbs, against
    /// `num-bigint`.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn signed_widening_products_match_big_integers() {
      widening_products_by_magnitudes::<1>();
      widening_products_by_magnitudes::<2>();
      widening_products_by_magnitudes::<3>();
      widening_products_by_magnitudes::<4>();
      widening_products_by_magnitudes::<8>();
      assert_eq!(widening_mul::<0>(&[], &[]), ([], []));
    }

    /// Checks the upper `widening_mul` in a storage of 64 limbs: `-1`, `MIN` and a negative value
    /// of 2 limbs by values of 1, 40 and 64 limbs, and two negative values of 40 limbs, against
    /// `num-bigint`. An array of 64 limbs of 128 bits is 1 KiB, held in this frame alone.
    #[inline(never)]
    fn check_short_negative_of_wide_storage() {
      let mut rng = Rng(0x6451_9eed);
      let mut mag_of = |len: usize| {
        let mut mag = [0; 64];
        for limb in &mut mag[..len] {
          *limb = rng.limb();
        }
        mag[len - 1] = mag[len - 1].max(1);
        if len == 64 {
          mag[63] &= HIGH - 1;
          if mag[63] == 0 {
            mag[63] = 1;
          }
        }
        mag
      };
      let short_neg_2 = neg(&mag_of(2));
      let lefts = [[Limb::MAX; 64], min::<64>(), short_neg_2];
      let mut rights = Vec::new();
      for len in [1, 40, 64] {
        let pos = mag_of(len);
        rights.push(pos);
        rights.push(neg(&pos));
      }
      let check = |lhs: &[Limb; 64], rhs: &[Limb; 64]| {
        let (a, b) = (bigint::from_limbs(lhs, true), bigint::from_limbs(rhs, true));
        let (low, high) = widening_mul(lhs, rhs);
        assert_eq!(
          bigint::from_limbs(&[low, high].concat(), true),
          &a * &b,
          "{a} * {b}"
        );
      };
      for lhs in &lefts {
        for rhs in &rights {
          check(lhs, rhs);
          check(rhs, lhs);
        }
      }
      let neg_40_a = neg(&mag_of(40));
      let neg_40_b = neg(&mag_of(40));
      check(&neg_40_a, &neg_40_b);
    }

    /// Short negative operands and Karatsuba through magnitudes in a storage of 64 limbs.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn a_short_negative_operand_of_a_wide_storage() {
      check_short_negative_of_wide_storage();
    }

    /// Checks `carrying_add_bits` and `borrowing_sub_bits` of each width of `N` limbs at the signed
    /// operands of the arithmetic of a width: without a carry or a borrow against
    /// `overflowing_add_bits` and `overflowing_sub_bits`, and with one against `num-bigint`, the
    /// result wrapped to the width, the flag of a result outside its range, and that the result
    /// has the width.
    fn carries_bits_against_big_integers<const N: usize>() {
      let mut rng = Rng(0xca22_5167 ^ N as u64);
      for bits in bigint::arithmetic_widths(B, N) {
        let (min, max) = (bigint::min(bits, true), bigint::max(bits, true));
        // No limbs hold only zero, from which nothing random is drawn.
        let samples = bigint::arithmetic_samples(bits, B, &min, &max, || match N {
          0 => BigInt::ZERO,
          _ => bigint::from_limbs(&rng.signed::<N>(), true),
        });
        let limbs: Vec<[Limb; N]> = samples
          .iter()
          .map(|value| bigint::to_limbs_of(value, true).expect("in range"))
          .collect();
        // `exact` is `lhs op rhs op 1`, and `computed` its result in the layer.
        let check = |exact: BigInt, computed: ([Limb; N], bool), lhs: &BigInt, op, rhs: &BigInt| {
          let (result, overflow) = computed;
          assert_eq!(
            bigint::from_limbs(&result, true),
            bigint::wrap(&exact, bits, &min),
            "{lhs} {op} {rhs} {op} 1 in {bits} bits"
          );
          assert_eq!(
            overflow,
            exact < min || max < exact,
            "{lhs} {op} {rhs} {op} 1 in {bits} bits"
          );
          assert!(
            fits_bits(&result, bits),
            "{lhs} {op} {rhs} {op} 1 in {bits} bits"
          );
        };
        for (a, x) in samples.iter().zip(&limbs) {
          for (b, y) in samples.iter().zip(&limbs) {
            assert_eq!(
              carrying_add_bits(x, y, false, bits),
              overflowing_add_bits(x, y, bits),
              "{a} + {b} in {bits} bits"
            );
            assert_eq!(
              borrowing_sub_bits(x, y, false, bits),
              overflowing_sub_bits(x, y, bits),
              "{a} - {b} in {bits} bits"
            );
            check(a + b + 1u8, carrying_add_bits(x, y, true, bits), a, '+', b);
            check(a - b - 1u8, borrowing_sub_bits(x, y, true, bits), a, '-', b);
          }
        }
      }
    }

    /// `carrying_add_bits` and `borrowing_sub_bits` against `num-bigint` at the widths and the
    /// signed operands of the arithmetic of a width, zero bits and one bit among them, at no limbs
    /// to three.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn carrying_add_and_borrowing_sub_match_big_integers() {
      carries_bits_against_big_integers::<0>();
      carries_bits_against_big_integers::<1>();
      carries_bits_against_big_integers::<2>();
      carries_bits_against_big_integers::<3>();
    }

    /// Checks `add_unsigned_bits` and `sub_unsigned_bits` of each width of `N` limbs against
    /// `num-bigint`, at the signed and unsigned operands of the arithmetic of a width: the result
    /// wrapped to the width, the overflow flag, and that the result has the width.
    fn mixed_unsigned_bits_against_big_integers<const N: usize>() {
      let mut rng = Rng(0x516e_d0bc ^ N as u64);
      for bits in bigint::arithmetic_widths(B, N) {
        let (s_min, s_max) = (bigint::min(bits, true), bigint::max(bits, true));
        let (u_min, u_max) = (bigint::min(bits, false), bigint::max(bits, false));
        let s_samples = bigint::arithmetic_samples(bits, B, &s_min, &s_max, || match N {
          0 => BigInt::ZERO,
          _ => bigint::from_limbs(&rng.signed::<N>(), true),
        });
        let u_samples = bigint::arithmetic_samples(bits, B, &u_min, &u_max, || match N {
          0 => BigInt::ZERO,
          _ => bigint::from_limbs(&unsigned_abs(&rng.signed::<N>()), false),
        });
        let s_limbs: Vec<[Limb; N]> = s_samples
          .iter()
          .map(|value| bigint::to_limbs_of(value, true).expect("in range"))
          .collect();
        let u_limbs: Vec<[Limb; N]> = u_samples
          .iter()
          .map(|value| bigint::to_limbs_of(value, false).expect("in range"))
          .collect();
        let check = |exact: BigInt, computed: ([Limb; N], bool), lhs: &BigInt, op, rhs: &BigInt| {
          let (result, overflow) = computed;
          assert_eq!(
            bigint::from_limbs(&result, true),
            bigint::wrap(&exact, bits, &s_min),
            "{lhs} {op} {rhs} in {bits} bits"
          );
          assert_eq!(
            overflow,
            exact < s_min || s_max < exact,
            "{lhs} {op} {rhs} in {bits} bits"
          );
          assert!(fits_bits(&result, bits), "{lhs} {op} {rhs} in {bits} bits");
        };
        for (a, x) in s_samples.iter().zip(&s_limbs) {
          for (b, y) in u_samples.iter().zip(&u_limbs) {
            check(a + b, add_unsigned_bits(x, y, bits), a, '+', b);
            check(a - b, sub_unsigned_bits(x, y, bits), a, '-', b);
          }
        }
      }
    }

    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn mixed_unsigned_bits_match_big_integers() {
      mixed_unsigned_bits_against_big_integers::<0>();
      mixed_unsigned_bits_against_big_integers::<1>();
      mixed_unsigned_bits_against_big_integers::<2>();
      mixed_unsigned_bits_against_big_integers::<3>();
    }

    /// Every pair of values of 0 to 5 bits, or under Miri of 0 to 3, for `add_unsigned_bits` and
    /// `sub_unsigned_bits` in `N` limbs, against `i64` arithmetic. Requires `N >= 1`.
    fn every_mixed_unsigned_of_a_few_bits<const N: usize>() {
      let unsigned_limbs = |value: i64| {
        let mut array = [0; N];
        array[0] = value as Limb;
        array
      };
      let signed_limbs = |value: i64| {
        let fill = if value < 0 { Limb::MAX } else { 0 };
        let mut array = [fill; N];
        array[0] = (value as i128) as Limb;
        array
      };
      let widest = if cfg!(miri) { 3 } else { 5 };
      for bits in 0..=widest {
        let u_max = (1i64 << bits) - 1;
        let (s_min, s_max) = match bits {
          0 => (0, 0),
          _ => (-(1i64 << (bits - 1)), (1i64 << (bits - 1)) - 1),
        };
        let wrapped = |exact: i64| {
          let value = (exact - s_min).rem_euclid(1 << bits) + s_min;
          (signed_limbs(value), exact < s_min || s_max < exact)
        };
        for a in s_min..=s_max {
          let x = signed_limbs(a);
          for b in 0..=u_max {
            let y = unsigned_limbs(b);
            assert_eq!(
              add_unsigned_bits(&x, &y, bits),
              wrapped(a + b),
              "{a} + {b} in {bits} bits"
            );
            assert_eq!(
              sub_unsigned_bits(&x, &y, bits),
              wrapped(a - b),
              "{a} - {b} in {bits} bits"
            );
          }
        }
      }
    }

    #[test]
    fn every_mixed_unsigned_operation_of_a_few_bits() {
      assert_eq!(add_unsigned_bits::<0>(&[], &[], 0), ([], false));
      assert_eq!(sub_unsigned_bits::<0>(&[], &[], 0), ([], false));
      every_mixed_unsigned_of_a_few_bits::<1>();
      every_mixed_unsigned_of_a_few_bits::<2>();
    }

    /// Checks signed `extract_bits` in `N` limbs across widths up to `min(B * N, 128)` bits and
    /// valid starting positions of 128-bit source patterns, against the bit-by-bit model.
    fn extract_bits_against_bit_model<const N: usize>(sources: &[u128]) {
      let mut widths = bigint::arithmetic_widths(B, N);
      widths.extend([0, 1, 7, 8, 15, 16, 31, 32, 63, 64, 65, 127, 128]);
      widths.retain(|&bits| bits <= B * N as u32 && bits <= 128);
      widths.sort_unstable();
      widths.dedup();
      for bits in widths {
        let max_start = 128 - bits;
        let starts: Vec<u32> = if cfg!(miri) {
          let mut starts = vec![
            0,
            1,
            7,
            8,
            31,
            32,
            63,
            64,
            max_start.saturating_sub(1),
            max_start,
          ];
          starts.retain(|&s| s <= max_start);
          starts.sort_unstable();
          starts.dedup();
          starts
        } else {
          bigint::with_ends(
            (0..=max_start).step_by(7),
            [
              0,
              1,
              7,
              8,
              15,
              16,
              31,
              32,
              63,
              64,
              95,
              96,
              max_start.saturating_sub(1),
              max_start,
            ]
            .into_iter()
            .filter(|&s| s <= max_start),
          )
        };
        for &source in sources {
          for &start in &starts {
            let field = bigint::model::pattern(bits, |k| (source >> (start + k)) & 1 == 1);
            let expected: [Limb; N] = bigint::limbs_of_pattern(&field, true);
            let got = extract_bits::<N>(source, start, bits);
            assert_eq!(
              got,
              expected,
              "{source:#x} at {start}..{} signed in {N} limbs",
              start + bits
            );
            assert!(fits_bits(&got, bits));
          }
        }
      }
    }

    #[test]
    fn extract_bits_matches_bit_model() {
      const EMPTY_AT_END: [Limb; 0] = extract_bits::<0>(u128::MAX, 128, 0);
      const ONE_NIBBLE: [Limb; 1] = extract_bits::<1>(0xdead_beef, 12, 4);
      assert!(EMPTY_AT_END.is_empty());
      assert_eq!(ONE_NIBBLE, [Limb::MAX - 4]);

      let sources = bigint::thin(bigint::structured_patterns(128));
      extract_bits_against_bit_model::<0>(&sources);
      extract_bits_against_bit_model::<1>(&sources);
      extract_bits_against_bit_model::<2>(&sources);
      extract_bits_against_bit_model::<3>(&sources);
      extract_bits_against_bit_model::<17>(&sources);
    }

    /// Every value of 0 to 3 bits, or under Miri of 0 to 2, as each operand, the carry and the
    /// addend of `carrying_mul_bits` and `carrying_mul_add_bits` in `N` limbs, and every pair of
    /// values of 0 to 5 bits, or under Miri of 0 to 3, with each carry and borrow, against `i64`
    /// arithmetic. Requires `N >= 1`.
    fn every_signed_product_and_carry<const N: usize>() {
      // The range of `bits` bits, from `-2^(bits - 1)` to `2^(bits - 1) - 1`, or zero at zero bits.
      let range = |bits: u32| match bits {
        0 => (0, 0),
        _ => (-(1i64 << (bits - 1)), (1i64 << (bits - 1)) - 1),
      };
      let widest = if cfg!(miri) { 2 } else { 3 };
      for bits in 0..=widest {
        let (min, max) = range(bits);
        let modulus = 1i64 << bits;
        // The low half unsigned, and the high half the quotient rounded down.
        let halves = |exact: i64| {
          (
            limbs::<N>(exact.rem_euclid(modulus)),
            limbs::<N>(exact.div_euclid(modulus)),
          )
        };
        for a in min..=max {
          let x = limbs::<N>(a);
          for b in min..=max {
            let y = limbs::<N>(b);
            for c in min..=max {
              let z = limbs::<N>(c);
              assert_eq!(
                carrying_mul_bits(&x, &y, &z, bits),
                halves(a * b + c),
                "{a} * {b} + {c} in {bits} bits"
              );
              for d in min..=max {
                assert_eq!(
                  carrying_mul_add_bits(&x, &y, &z, &limbs::<N>(d), bits),
                  halves(a * b + c + d),
                  "{a} * {b} + {c} + {d} in {bits} bits"
                );
              }
            }
          }
        }
      }
      let widest = if cfg!(miri) { 3 } else { 5 };
      for bits in 0..=widest {
        let (min, max) = range(bits);
        // `exact` wrapped to the range, and whether it is outside it.
        let wrapped = |exact: i64| {
          let value = (exact - min).rem_euclid(1 << bits) + min;
          (limbs::<N>(value), exact < min || max < exact)
        };
        for a in min..=max {
          for b in min..=max {
            let (x, y) = (limbs::<N>(a), limbs::<N>(b));
            for flag in [false, true] {
              let one = i64::from(flag);
              assert_eq!(
                carrying_add_bits(&x, &y, flag, bits),
                wrapped(a + b + one),
                "{a} + {b} + {one} in {bits} bits"
              );
              assert_eq!(
                borrowing_sub_bits(&x, &y, flag, bits),
                wrapped(a - b - one),
                "{a} - {b} - {one} in {bits} bits"
              );
            }
          }
        }
      }
    }

    #[test]
    fn every_product_and_carry_of_a_few_bits() {
      every_signed_product_and_carry::<1>();
      every_signed_product_and_carry::<2>();
    }

    /// The edges of the products and the carries by name, in one limb: at one bit, where the values
    /// are -1 and 0, `-1 * -1 + 0` and `-1 * 0 + -1 + -1`; at 7 bits, from -64 to 63, the
    /// extremes `MIN * MIN + MAX + MAX` and `MIN * MAX + MIN + MIN`, `MAX + 0 + 1` and
    /// `-1 + MIN + 1`, whose two steps both overflow, and the borrows that mirror them; and at zero
    /// bits a carry and a borrow, which leave the range.
    #[test]
    fn products_and_carries_at_the_edges() {
      let (minus_one, zero) = (limbs::<1>(-1), limbs::<1>(0));
      // -1 * -1 + 0 is 1, which is 1 + 0 * 2, and -1 * 0 - 1 - 1 is -2, which is 0 + -1 * 2.
      assert_eq!(
        carrying_mul_bits(&minus_one, &minus_one, &zero, 1),
        (limbs::<1>(1), zero)
      );
      assert_eq!(
        carrying_mul_add_bits(&minus_one, &zero, &minus_one, &minus_one, 1),
        (zero, minus_one)
      );
      let (min, max) = (min_of_bits::<1>(7), max_of_bits::<1>(7));
      // 4096 + 63 + 63 is 4222, which is 126 + 32 * 128, and -4032 - 64 - 64 is -4160, which is
      // 64 + -33 * 128.
      assert_eq!(
        carrying_mul_add_bits(&min, &min, &max, &max, 7),
        (limbs::<1>(126), limbs::<1>(32))
      );
      assert_eq!(
        carrying_mul_add_bits(&min, &max, &min, &min, 7),
        (limbs::<1>(64), limbs::<1>(-33))
      );
      // 63 + 0 + 1 is 64, which wraps to -64; -1 + -64 wraps to 63, and one more back to -64,
      // which is in range.
      assert_eq!(carrying_add_bits(&max, &zero, true, 7), (min, true));
      assert_eq!(carrying_add_bits(&minus_one, &min, true, 7), (min, false));
      // -64 - 0 - 1 is -65, which wraps to 63; 0 - -64 wraps to -64, and one less back to 63.
      assert_eq!(borrowing_sub_bits(&min, &zero, true, 7), (max, true));
      assert_eq!(borrowing_sub_bits(&zero, &min, true, 7), (max, false));
      // Zero bits hold only zero, which a carry or a borrow leaves.
      assert_eq!(carrying_add_bits(&zero, &zero, true, 0), (zero, true));
      assert_eq!(borrowing_sub_bits(&zero, &zero, true, 0), (zero, true));
      assert_eq!(carrying_add_bits::<0>(&[], &[], true, 0), ([], true));
      assert_eq!(borrowing_sub_bits::<0>(&[], &[], true, 0), ([], true));
    }

    /// The magnitude of `-2^4095`, the smallest value of 4096 bits, has 1233 digits, and that of
    /// `-2^511` has 154.
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn digits_of_the_smallest_value_of_64_limbs() {
      let min = min_of_bits::<{ (WIDEST / B) as usize }>(WIDEST);
      let expected = (-bigint::from_limbs(&min, true)).to_string();
      assert_eq!(expected.len(), if WIDEST == 4096 { 1233 } else { 154 });
      let mut buf = vec![0; expected.len()];
      assert_eq!(
        crate::int::unsigned::$unsigned::write_digits_into(&unsigned_abs(&min), &mut buf),
        0
      );
      assert_eq!(buf, expected.as_bytes());
    }

    fn powers_of_ten<const N: usize>() {
      let max_exp = bigint::max_exp(&bigint::from_limbs(&max::<N>(), true));
      // Under Miri, the exponents around one and two scaling steps of the lower layer.
      for exp in bigint::exponents_by(max_exp, Limb::MAX.ilog10()) {
        assert_eq!(
          bigint::from_limbs(&pow10::<N>(exp), true),
          bigint::pow10(exp)
        );
        assert_eq!(
          bigint::from_limbs(&max_magnitude::<N>(exp), true),
          bigint::pow10(exp) - 1u8
        );
      }
    }

    #[test]
    fn pow10_and_max_magnitude() {
      powers_of_ten::<1>();
      powers_of_ten::<2>();
      powers_of_ten::<3>();
      powers_of_ten::<8>();
    }

    /// Checks the functions of a width that divide, round a quotient or relate two values, on `a`
    /// and `b` of `bits` bits, in `N` limbs `x` and `y` of two's complement, against `num-bigint`:
    /// each result is the exact one, or that wrapped to the width with its overflow flag, as for
    /// `MIN / -1`, and has the width; the absolute difference is unsigned. A zero divisor gives
    /// `None`.
    fn check_division_bits<const N: usize>(
      a: &BigInt,
      x: &[Limb; N],
      b: &BigInt,
      y: &[Limb; N],
      bits: u32,
    ) {
      let (min, max) = (bigint::min(bits, true), bigint::max(bits, true));
      let big = |limbs: &[Limb; N]| bigint::from_limbs(limbs, true);
      // `exact` wrapped to the width, and whether it is outside the range.
      let wrapped = |exact: &BigInt| {
        (
          bigint::wrap(exact, bits, &min),
          *exact < min || max < *exact,
        )
      };
      let zero = BigInt::ZERO;
      // `/` rounds toward zero.
      assert_eq!(
        big(&midpoint(x, y)),
        (a + b) / 2u8,
        "midpoint of {a} and {b}"
      );
      let difference = if a < b { b - a } else { a - b };
      assert_eq!(
        bigint::from_limbs(&abs_diff(x, y), false),
        difference,
        "|{a} - {b}|"
      );
      let divisor_g = {
        use num_integer::Integer;
        BigInt::from(a.magnitude().gcd(b.magnitude()))
      };
      let unsigned_max = bigint::max(bits, false);
      assert_eq!(
        bigint::from_limbs(&gcd(x, y), false),
        divisor_g,
        "gcd({a}, {b})"
      );
      assert_eq!(
        bigint::from_limbs(&gcd_at(x, y, crate::layout::Work::Heap), false),
        divisor_g,
        "gcd_at({a}, {b})"
      );
      let exact_lcm = {
        use num_integer::Integer;
        BigInt::from(a.magnitude().lcm(b.magnitude()))
      };
      let expected_lcm = (exact_lcm <= unsigned_max).then_some(exact_lcm);
      assert_eq!(
        checked_lcm_bits(x, y, bits).map(|lcm| bigint::from_limbs(&lcm, false)),
        expected_lcm,
        "lcm({a}, {b}) in {bits} bits"
      );
      assert_eq!(
        checked_lcm_bits_at(x, y, bits, crate::layout::Work::Heap)
          .map(|lcm| bigint::from_limbs(&lcm, false)),
        expected_lcm,
        "lcm_at({a}, {b}) in {bits} bits"
      );
      let expected_ext = {
        use num_integer::Integer;
        if *a == zero && *b == zero {
          (zero.clone(), zero.clone(), zero.clone())
        } else {
          let bezout = a.extended_gcd(b);
          assert_eq!(a * &bezout.x + b * &bezout.y, bezout.gcd);
          (bezout.gcd, bezout.x, bezout.y)
        }
      };
      let (eg, ex, ey) = extended_gcd(x, y);
      assert_eq!(
        (bigint::from_limbs(&eg, false), big(&ex), big(&ey)),
        expected_ext,
        "extended_gcd({a}, {b})"
      );
      assert_eq!(
        extended_gcd_at(x, y, crate::layout::Work::Heap),
        (eg, ex, ey),
        "extended_gcd_at({a}, {b})"
      );
      assert!(fits_bits(&ex, bits), "x fits {bits} bits for ({a}, {b})");
      assert!(fits_bits(&ey, bits), "y fits {bits} bits for ({a}, {b})");
      if *b == zero {
        assert_eq!(div_rem_bits(x, y, bits), None);
        assert_eq!(div_rem_euclid_bits(x, y, bits), None);
        assert_eq!(div_floor_bits(x, y, bits), None);
        assert_eq!(div_ceil_bits(x, y, bits), None);
        assert_eq!(next_multiple_of_bits(x, y, bits), None);
        assert_eq!(checked_div_exact_bits(x, y, bits), None);
        return;
      }
      let (quotient, remainder) = (a / b, a % b);
      let (truncated, overflow) = wrapped(&quotient);
      let division = div_rem_bits(x, y, bits).expect("a nonzero divisor");
      assert_eq!(
        (big(&division.0), big(&division.1), division.2),
        (truncated, remainder.clone(), overflow),
        "{a} / {b} in {bits} bits"
      );
      assert!(fits_bits(&division.0, bits), "{a} / {b} in {bits} bits");
      let (euclid_quotient, euclid_remainder) = bigint::div_rem_euclid(a, b);
      let (euclid, euclid_overflow) = wrapped(&euclid_quotient);
      let division = div_rem_euclid_bits(x, y, bits).expect("a nonzero divisor");
      assert_eq!(
        (big(&division.0), big(&division.1), division.2),
        (euclid, euclid_remainder, euclid_overflow),
        "{a} / {b} in {bits} bits, Euclidean"
      );
      assert!(fits_bits(&division.0, bits), "{a} / {b} in {bits} bits");
      for (name, result, exact) in [
        ("floor", div_floor_bits(x, y, bits), bigint::div_floor(a, b)),
        ("ceiling", div_ceil_bits(x, y, bits), bigint::div_ceil(a, b)),
        (
          "next multiple",
          next_multiple_of_bits(x, y, bits),
          bigint::next_multiple_of(a, b),
        ),
      ] {
        let (value, flag) = result.expect("a nonzero divisor");
        assert_eq!(
          (big(&value), flag),
          wrapped(&exact),
          "the {name} of {a} and {b} in {bits} bits"
        );
        assert!(fits_bits(&value, bits), "the {name} of {a} and {b}");
      }
      assert_eq!(
        checked_div_exact_bits(x, y, bits).map(|exact| big(&exact)),
        (remainder == zero && !overflow).then_some(quotient),
        "{a} / {b} exactly"
      );
    }

    /// The bases at which the logarithms of `N` limbs are checked: negative ones and those below 2,
    /// which have none, powers of two, ten, bases of one limb and of two, and the largest value.
    fn bases<const N: usize>() -> Vec<(BigInt, [Limb; N])> {
      let one = BigInt::from(1u8);
      let limb = &one << B;
      let candidates = [
        BigInt::from(-2),
        BigInt::from(-1),
        BigInt::ZERO,
        one.clone(),
        BigInt::from(2u8),
        BigInt::from(3u8),
        BigInt::from(10u8),
        BigInt::from(16u8),
        BigInt::from(259u16),
        BigInt::from(1000u16),
        &limb - 1u8,
        limb.clone(),
        &limb + 3u8,
        bigint::from_limbs(&max_of_bits::<N>(B * N as u32), true),
      ];
      candidates
        .into_iter()
        .filter_map(|base| bigint::to_limbs_of(&base, true).map(|limbs| (base, limbs)))
        .collect()
    }

    /// Checks the powers, roots and logarithms of `a`, of `bits` bits, in `N` limbs `x` of two's
    /// complement, against `num-bigint`: a negative value has a root of every odd degree, rounded
    /// toward zero, and no square root or logarithm.
    fn check_powers_bits<const N: usize>(a: &BigInt, x: &[Limb; N], bits: u32) {
      let (min, max) = (bigint::min(bits, true), bigint::max(bits, true));
      let big = |limbs: &[Limb; N]| bigint::from_limbs(limbs, true);
      let exps = [
        0,
        1,
        2,
        3,
        bits.saturating_sub(1),
        bits,
        bits + 1,
        2 * bits + 1,
      ];
      for exp in exps.into_iter().chain([u32::MAX - 1, u32::MAX]) {
        let (value, overflow) = overflowing_pow_bits(x, exp, bits);
        assert_eq!(
          (big(&value), overflow),
          bigint::pow_bits(a, exp, bits, &min, &max),
          "{a}^{exp} in {bits} bits"
        );
        assert!(fits_bits(&value, bits), "{a}^{exp} in {bits} bits");
      }
      let negative = *a < BigInt::ZERO;
      assert_eq!(
        checked_isqrt(x).map(|root| big(&root)),
        (!negative).then(|| a.sqrt()),
        "the square root of {a}"
      );
      assert_eq!(checked_nth_root(x, 0), None);
      for n in [1, 2, 3, 4, 7, bits, bits + 1, u32::MAX] {
        if n > 0 {
          assert_eq!(
            checked_nth_root(x, n).map(|root| big(&root)),
            (!negative || n % 2 == 1).then(|| a.nth_root(n)),
            "the root {n} of {a}"
          );
        }
      }
      let log2 = (*a > BigInt::ZERO).then(|| u32::try_from(a.bits() - 1).expect("a width"));
      assert_eq!(checked_ilog2(x), log2, "log2({a})");
      assert_eq!(
        checked_ilog10(x),
        bigint::ilog(a, &BigInt::from(10u8)),
        "log10({a})"
      );
      for (base, limbs) in bases::<N>() {
        assert_eq!(
          checked_ilog(x, &limbs),
          bigint::ilog(a, &base),
          "log({a}) to the base {base}"
        );
      }
    }

    /// Checks the division, the powers, the roots and the logarithms of each width of `N` limbs
    /// against `num-bigint`, at the values of `bigint::arithmetic_samples` and their pairs.
    fn division_and_powers_against_big_integers<const N: usize>() {
      let mut rng = Rng(0xd1f1_51a1 ^ N as u64);
      for bits in widths::<N>() {
        let (min, max) = (bigint::min(bits, true), bigint::max(bits, true));
        // No limbs hold only zero, from which nothing random is drawn.
        let samples = bigint::arithmetic_samples(bits, B, &min, &max, || match N {
          0 => BigInt::ZERO,
          _ => bigint::from_limbs(&rng.signed::<N>(), true),
        });
        let limbs: Vec<[Limb; N]> = samples
          .iter()
          .map(|value| bigint::to_limbs_of(value, true).expect("in range"))
          .collect();
        for (a, x) in samples.iter().zip(&limbs) {
          check_powers_bits(a, x, bits);
          for (b, y) in samples.iter().zip(&limbs) {
            check_division_bits(a, x, b, y, bits);
          }
        }
      }
    }

    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn division_and_powers_of_a_width_match_big_integers() {
      division_and_powers_against_big_integers::<0>();
      division_and_powers_against_big_integers::<1>();
      division_and_powers_against_big_integers::<2>();
      division_and_powers_against_big_integers::<3>();
    }

    /// `MIN / -1` overflows at the full width, where the division of the magnitudes would not
    /// accept it, and at a partial width, where the storage holds the quotient: both wrap to `MIN`
    /// with the remainder zero. One bit holds only -1 and 0, so `-1 / -1` overflows, `-1` to an
    /// even power overflows, and every other division by -1 is exact.
    fn division_by_minus_one<const N: usize>() {
      let minus_one = [Limb::MAX; N];
      for bits in [1, B * N as u32 - 1, B * N as u32] {
        let min = min_of_bits::<N>(bits);
        assert_eq!(
          div_rem_bits(&min, &minus_one, bits),
          Some((min, [0; N], true))
        );
        assert_eq!(
          div_rem_euclid_bits(&min, &minus_one, bits),
          Some((min, [0; N], true))
        );
        assert_eq!(div_floor_bits(&min, &minus_one, bits), Some((min, true)));
        assert_eq!(div_ceil_bits(&min, &minus_one, bits), Some((min, true)));
        assert_eq!(
          next_multiple_of_bits(&min, &minus_one, bits),
          Some((min, false))
        );
        assert_eq!(checked_div_exact_bits(&min, &minus_one, bits), None);
        let above = overflowing_add_bits(&min, &super::$unsigned::one(), bits).0;
        if bits > 1 {
          let quotient = Some((max_of_bits::<N>(bits), [0; N], false));
          assert_eq!(div_rem_bits(&above, &minus_one, bits), quotient);
        }
      }
      assert_eq!(overflowing_pow_bits(&minus_one, 0, 1), (minus_one, true));
      assert_eq!(overflowing_pow_bits(&minus_one, 2, 1), (minus_one, true));
      assert_eq!(overflowing_pow_bits(&minus_one, 3, 1), (minus_one, false));
      assert_eq!(
        div_rem_bits(&[0; N], &minus_one, 1),
        Some(([0; N], [0; N], false))
      );
      assert_eq!(checked_div_exact_bits(&[0; N], &minus_one, 1), Some([0; N]));
    }

    #[test]
    fn division_by_minus_one_for_every_width() {
      division_by_minus_one::<1>();
      division_by_minus_one::<2>();
      division_by_minus_one::<3>();
      division_by_minus_one::<8>();
    }

    limb_layer_tests!(@bits true, cast_unsigned_bits);

    /// Checks `saturating_cast_unsigned_bits` at each width of `widths::<N>()` and each pattern
    /// of `bigint::bit_patterns_of` cut to the width, against the steps that it replaces, the cast
    /// of the value or, if it is negative, of the value with every bit shifted out, and against
    /// the bit model: the pattern read unsigned, or zero.
    fn saturating_cast_against_its_steps<const N: usize>() {
      let widths = widths::<N>();
      for pattern in bigint::bit_patterns_of::<Limb, N>(&widths) {
        for &width in &widths {
          let p = bigint::pattern_of_limbs(&pattern, width);
          let x = bigint::limbs_of_pattern::<Limb, N>(&p, true);
          let steps = if bit(&x, width.wrapping_sub(1), width) {
            cast_unsigned_bits(&unbounded_shl_bits(&x, width, width), width)
          } else {
            cast_unsigned_bits(&x, width)
          };
          let saturated = if model::sign(&p) {
            model::pattern(width, |_| false)
          } else {
            p.clone()
          };
          assert_eq!(
            [saturating_cast_unsigned_bits(&x, width), steps],
            [bigint::limbs_of_pattern::<Limb, N>(&saturated, false); 2],
            "{}",
            model::text(&p)
          );
        }
      }
    }

    /// `saturating_cast_unsigned_bits` against the steps that it replaces and the bit model, at
    /// the widths of the bit operations, zero bits and one bit among them, at no limbs to three.
    #[test]
    fn saturating_cast_unsigned_matches_its_steps() {
      saturating_cast_against_its_steps::<0>();
      saturating_cast_against_its_steps::<1>();
      saturating_cast_against_its_steps::<2>();
      saturating_cast_against_its_steps::<3>();
    }

    /// The decimal digits of the unsigned integer in `value`, as the integer core writes them.
    fn unsigned_decimal<const N: usize>(value: &[Limb; N]) -> Vec<u8> {
      let mut buf = vec![0; super::$unsigned::DIGITS_PER_LIMB * N.max(1)];
      let start = super::$unsigned::write_digits_into(value, &mut buf);
      buf[start..].to_vec()
    }

    /// The decimal text of `value`: `-` before the digits of its magnitude for a negative value.
    fn decimal_text<const N: usize>(value: &[Limb; N]) -> Vec<u8> {
      let digits = unsigned_decimal(&unsigned_abs(value));
      if is_negative(value) {
        [&b"-"[..], &digits[..]].concat()
      } else {
        digits
      }
    }

    /// The decimal texts at the limits of `bits` bits, from 2 to `B * N`, with what they parse to:
    /// the limits, and past them ten times each limit, `2^(bits - 1)` and `-(2^(bits - 1) + 1)`,
    /// which overflow.
    fn boundary_texts<const N: usize>(
      bits: u32,
    ) -> Vec<(Vec<u8>, Result<[Limb; N], IntErrorKind>)> {
      let (min, max) = (min_of_bits::<N>(bits), max_of_bits::<N>(bits));
      let (min_text, max_text) = (decimal_text(&min), decimal_text(&max));
      // `2^(bits - 1)`, the magnitude of `MIN`, and one more, as unsigned integers.
      let power = super::$unsigned::pow2::<N>(bits - 1);
      let above = super::$unsigned::overflowing_add(&power, &super::$unsigned::one()).0;
      vec![
        (min_text.clone(), Ok(min)),
        (max_text.clone(), Ok(max)),
        ([&min_text[..], b"0"].concat(), Err(IntErrorKind::NegOverflow)),
        ([&max_text[..], b"0"].concat(), Err(IntErrorKind::PosOverflow)),
        (unsigned_decimal(&power), Err(IntErrorKind::PosOverflow)),
        (
          [&b"-"[..], &unsigned_decimal(&above)[..]].concat(),
          Err(IntErrorKind::NegOverflow),
        ),
      ]
    }

    limb_layer_tests!(@text true);

    // The lower layer writes the bytes and reads the byte at an index for both signs.
    use super::$unsigned::{byte_at, write_bytes};

    limb_layer_tests!(@bytes true);

    limb_layer_tests!(@words true, IntCore);

    limb_layer_tests!(@limbs true);

    limb_layer_tests!(@compare true);

    limb_layer_tests!(@float true);

    /// A shift whose whole-limb offset does not fit in 16 bits leaves the sign alone, as the
    /// offsets `1 << 16` and one more, `u32::MAX` and `B * N` do.
    #[test]
    fn shifts_by_offsets_wider_than_16_bits_leave_the_sign() {
      fn check<const N: usize>() {
        let width = B * N as u32;
        for shift in [B << 16, (B << 16) + 1, u32::MAX, width] {
          assert_eq!(sar(&[Limb::MAX; N], shift), [Limb::MAX; N], ">> {shift}");
          assert_eq!(sar(&[1; N], shift), [0; N], ">> {shift}");
        }
      }
      check::<1>();
      check::<3>();
    }

    /// Checks the arithmetic shift of whole limbs on `p`, a pattern of `B * N` bits in two's
    /// complement, against the bit model, at each amount of `shifts`.
    fn check_whole_limbs<const N: usize>(p: &[bool], shifts: &[u32]) {
      let x = bigint::limbs_of_pattern::<Limb, N>(p, true);
      for &shift in shifts {
        assert_eq!(
          sar(&x, shift),
          bigint::limbs_of_pattern::<Limb, N>(&model::shr(p, shift, true), true),
          "{} >> {shift}",
          model::text(p)
        );
      }
    }

    /// Thresholds lowered so that the products, the divisions and the powers of a few limbs take
    /// their recursive and whole-inverse paths.
    const LOWERED_MODULAR: super::$unsigned::Thresholds = super::$unsigned::Thresholds {
      karatsuba: 2,
      square_karatsuba: 2,
      low_product: 2,
      toom4: 4,
      square_toom4: 10,
      toom3: 3,
      square_toom3: 5,
      division_halves: 4,
      hensel_halves: 2,
      whole_inverse: 2,
      gcd_long: usize::MAX,
      gcdext_long: usize::MAX,
      hgcd: usize::MAX,
      matrix_strassen: usize::MAX,
    };

    /// `value` modulo `modulus`, from zero to `|modulus| - 1`.
    fn big_residue(value: &BigInt, modulus: &BigInt) -> BigInt {
      bigint::div_rem_euclid(value, modulus).1
    }

    /// The inverse of `value` modulo the positive `modulus`, zero at the modulus one.
    fn big_inverse(value: &BigInt, modulus: &BigInt) -> Option<BigInt> {
      if *modulus == BigInt::from(1u8) {
        Some(BigInt::ZERO)
      } else {
        big_residue(value, modulus).modinv(modulus)
      }
    }

    /// `base^exp` modulo the positive `modulus`, a negative `exp` raising the inverse of `base`.
    fn big_power(base: &BigInt, exp: &BigInt, modulus: &BigInt) -> Option<BigInt> {
      if *modulus == BigInt::from(1u8) {
        return Some(BigInt::ZERO);
      }
      if *exp < BigInt::ZERO {
        Some(big_inverse(base, modulus)?.modpow(&-exp, modulus))
      } else {
        Some(big_residue(base, modulus).modpow(exp, modulus))
      }
    }

    /// `base^exp` modulo `|modulus|` for small integers, a negative `exp` raising the inverse.
    fn small_power(base: i64, exp: i64, modulus: i64) -> Option<i64> {
      let modulus = modulus.abs();
      if modulus == 1 {
        return Some(0);
      }
      let mut base = base.rem_euclid(modulus);
      if exp < 0 {
        base = (1..modulus).find(|x| (base * x) % modulus == 1)?;
      }
      let (mut power, mut exp) = (1, exp.unsigned_abs());
      while exp > 0 {
        if exp & 1 == 1 {
          power = power * base % modulus;
        }
        base = base * base % modulus;
        exp >>= 1;
      }
      Some(power)
    }

    /// Checks the arithmetic modulo a modulus, its heap twins and its bodies on exact-need dirty
    /// working space, for operands and moduli of either sign at width `N >= 1`, against
    /// `num-bigint` on `|modulus|`.
    fn signed_modular_family_at<const N: usize>(seed: u64) {
      let mut rng = Rng(seed);
      let heap = crate::layout::Work::Heap;
      let thresholds = [LOWERED_MODULAR, super::$unsigned::THRESHOLDS];
      let (zero, one, minus_one) = ([0; N], limbs::<N>(1), limbs::<N>(-1));
      let (min, max) = (min::<N>(), max::<N>());
      let mut min_plus_one = min;
      min_plus_one[0] |= 1;

      assert_eq!(add_mod(&one, &one, &zero), None);
      assert_eq!(sub_mod(&one, &one, &zero), None);
      assert_eq!(neg_mod(&one, &zero), None);
      assert_eq!(mul_mod(&one, &one, &zero), None);
      assert_eq!(inv_mod(&one, &zero), None);
      assert_eq!(pow_mod(&one, &minus_one, &zero), None);
      assert_eq!(add_mod_at(&one, &one, &zero, heap), None);
      assert_eq!(sub_mod_at(&one, &one, &zero, heap), None);
      assert_eq!(neg_mod_at(&one, &zero, heap), None);
      assert_eq!(mul_mod_at(&one, &one, &zero, heap), None);
      assert_eq!(inv_mod_at(&one, &zero, heap), None);
      assert_eq!(pow_mod_at(&one, &minus_one, &zero, heap), None);

      // `MIN` as the modulus counts by its magnitude, and as an operand by its value.
      assert_eq!(neg_mod(&one, &min), Some(max));
      assert_eq!(add_mod(&minus_one, &zero, &min), Some(max));
      assert_eq!(inv_mod(&minus_one, &min), Some(Some(max)));
      assert_eq!(add_mod(&min, &zero, &minus_one), Some(zero));
      assert_eq!(add_mod(&min, &zero, &min), Some(zero));
      assert_eq!(mul_mod(&min, &minus_one, &min), Some(zero));
      assert_eq!(pow_mod(&minus_one, &min, &min), Some(Some(one)));
      assert_eq!(inv_mod(&zero, &minus_one), Some(Some(zero)));
      assert_eq!(pow_mod(&zero, &minus_one, &minus_one), Some(Some(zero)));
      if B * N as u32 >= 4 {
        let (two, four) = (limbs::<N>(2), limbs::<N>(4));
        assert_eq!(pow_mod(&two, &minus_one, &four), Some(None));
        assert_eq!(pow_mod_at(&two, &minus_one, &four, heap), Some(None));
        assert_eq!(pow_mod(&zero, &minus_one, &four), Some(None));
      }

      let mut values = vec![zero, one, minus_one, min, max, min_plus_one];
      if B * N as u32 >= 3 {
        values.extend([limbs::<N>(2), limbs::<N>(-2)]);
      }
      let draws = if cfg!(miri) { 1 } else { 3 };
      for _ in 0..draws * N {
        values.push(rng.signed::<N>());
      }
      let exps: Vec<[Limb; N]> = values.iter().copied().take(10).collect();
      let mut moduli: Vec<[Limb; N]> = values.iter().copied().filter(|m| !is_zero(m)).collect();
      for bits in [1, B - 1, B, 2 * B - 1, 2 * B] {
        if bits + 1 < B * N as u32 {
          let power = super::$unsigned::pow2::<N>(bits);
          moduli.extend([power, neg(&power)]);
        }
      }

      for m in &moduli {
        let big_m = bigint::from_limbs(m, true);
        let m_abs = if big_m < BigInt::ZERO { -&big_m } else { big_m.clone() };
        let mm = mag_slice(m);
        for a in &values {
          let big_a = bigint::from_limbs(a, true);
          let ma = mag_slice(a);

          let got_neg = neg_mod(a, m).expect("nonzero modulus");
          assert_eq!(neg_mod_at(a, m, heap), Some(got_neg));
          assert_eq!(bigint::from_limbs(&got_neg, true), big_residue(&-&big_a, &m_abs));
          if super::$unsigned::rem_mag_takes_work(ma, mm) {
            for t in thresholds {
              let need = super::$unsigned::rem_slice_need(ma.len, mm.len, t);
              for fill in [Limb::MAX, 0] {
                let mut work = vec![fill; need];
                assert_eq!(neg_mod_in(a, m, &mut work, t), got_neg);
              }
            }
          }

          let got_inv = inv_mod(a, m).expect("nonzero modulus");
          assert_eq!(inv_mod_at(a, m, heap), Some(got_inv));
          let expected_inv = big_inverse(&big_a, &m_abs);
          assert_eq!(got_inv.map(|v| bigint::from_limbs(&v, true)), expected_inv);
          if ma.len >= 1 && !mm.is_one() {
            for t in thresholds {
              let need = super::$unsigned::inv_mod_need(ma.len, mm.len, t);
              for fill in [Limb::MAX, 0] {
                let mut work = vec![fill; need];
                assert_eq!(inv_mod_in(a, m, &mut work, t), got_inv);
              }
            }
          }

          for b in &values {
            let big_b = bigint::from_limbs(b, true);
            let mb = mag_slice(b);

            let got_add = add_mod(a, b, m).expect("nonzero modulus");
            assert_eq!(add_mod_at(a, b, m, heap), Some(got_add));
            let expected_add = big_residue(&(&big_a + &big_b), &m_abs);
            assert_eq!(bigint::from_limbs(&got_add, true), expected_add);
            let got_sub = sub_mod(a, b, m).expect("nonzero modulus");
            assert_eq!(sub_mod_at(a, b, m, heap), Some(got_sub));
            let expected_sub = big_residue(&(&big_a - &big_b), &m_abs);
            assert_eq!(bigint::from_limbs(&got_sub, true), expected_sub);
            for t in thresholds {
              let need = add_mod_need(ma, mb, mm, t);
              if need > 0 {
                for fill in [Limb::MAX, 0] {
                  let mut work = vec![fill; need];
                  assert_eq!(add_mod_in(a, b, m, &mut work, t), got_add);
                  let mut work = vec![fill; need];
                  assert_eq!(sub_mod_in(a, b, m, &mut work, t), got_sub);
                }
              }
            }

            let got_mul = mul_mod(a, b, m).expect("nonzero modulus");
            assert_eq!(mul_mod_at(a, b, m, heap), Some(got_mul));
            let expected_mul = big_residue(&(&big_a * &big_b), &m_abs);
            assert_eq!(bigint::from_limbs(&got_mul, true), expected_mul);
            if ma.len >= 1 && mb.len >= 1 && mm.len >= 2 {
              for t in thresholds {
                let need = mul_mod_need(ma, mb, mm.len, N, t);
                for fill in [Limb::MAX, 0] {
                  let mut work = vec![fill; need];
                  assert_eq!(mul_mod_in(a, b, m, &mut work, t), got_mul);
                }
              }
            }
          }

          for e in &exps {
            let big_e = bigint::from_limbs(e, true);
            let me = mag_slice(e);
            let got_pow = pow_mod(a, e, m).expect("nonzero modulus");
            assert_eq!(pow_mod_at(a, e, m, heap), Some(got_pow));
            let expected_pow = big_power(&big_a, &big_e, &m_abs);
            assert_eq!(got_pow.map(|v| bigint::from_limbs(&v, true)), expected_pow);
            if me.len >= 1 && !mm.is_one() {
              let t_bits = lowest_one(m).unwrap_or(0);
              let caps = [1, super::$unsigned::table_arrays(N) * N];
              for (t, cap) in thresholds.into_iter().zip(caps) {
                let need = pow_mod_need(ma, me, mm, t_bits, cap, t);
                for fill in [Limb::MAX, 0] {
                  let mut work = vec![fill; need];
                  assert_eq!(pow_mod_in(a, e, m, cap, &mut work, t), got_pow);
                }
              }
            }
          }
        }
      }
    }

    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn signed_modular_family() {
      let empty: [Limb; 0] = [];
      let heap = crate::layout::Work::Heap;
      assert_eq!(add_mod(&empty, &empty, &empty), None);
      assert_eq!(sub_mod(&empty, &empty, &empty), None);
      assert_eq!(neg_mod(&empty, &empty), None);
      assert_eq!(mul_mod(&empty, &empty, &empty), None);
      assert_eq!(inv_mod(&empty, &empty), None);
      assert_eq!(pow_mod(&empty, &empty, &empty), None);
      assert_eq!(add_mod_at(&empty, &empty, &empty, heap), None);
      assert_eq!(sub_mod_at(&empty, &empty, &empty, heap), None);
      assert_eq!(neg_mod_at(&empty, &empty, heap), None);
      assert_eq!(mul_mod_at(&empty, &empty, &empty, heap), None);
      assert_eq!(inv_mod_at(&empty, &empty, heap), None);
      assert_eq!(pow_mod_at(&empty, &empty, &empty, heap), None);

      // Every modulus of one 8-bit limb, against the arithmetic of `i64`.
      if B == 8 && !cfg!(miri) {
        for m in (-128..=127_i64).filter(|&m| m != 0) {
          let (ma, mu) = ([m as Limb], m.abs());
          for a in (-128..=127_i64).step_by(9) {
            let aa = [a as Limb];
            let negation = (-a).rem_euclid(mu);
            assert_eq!(neg_mod(&aa, &ma), Some([negation as Limb]));
            let inverse = small_power(a, -1, m).map(|x| [x as Limb]);
            assert_eq!(inv_mod(&aa, &ma), Some(inverse));
            for b in (-128..=127_i64).step_by(11) {
              let ba = [b as Limb];
              let sum = (a + b).rem_euclid(mu);
              assert_eq!(add_mod(&aa, &ba, &ma), Some([sum as Limb]));
              let difference = (a - b).rem_euclid(mu);
              assert_eq!(sub_mod(&aa, &ba, &ma), Some([difference as Limb]));
              let product = (a * b).rem_euclid(mu);
              assert_eq!(mul_mod(&aa, &ba, &ma), Some([product as Limb]));
              let power = small_power(a, b, m).map(|x| [x as Limb]);
              assert_eq!(pow_mod(&aa, &ba, &ma), Some(power), "{a}^{b} mod {m}");
            }
          }
        }
      }

      signed_modular_family_at::<1>(0x4840_0201);
      signed_modular_family_at::<2>(0x4840_0202);
      signed_modular_family_at::<3>(0x4840_0203);
      if bigint::tier().is_full() {
        signed_modular_family_at::<4>(0x4840_0204);
      }
    }

    /// Lowered half-GCD thresholds for signed `inv_mod_in` and negative-exponent `pow_mod_in`.
    const LOWERED_SIGNED_HGCD: super::$unsigned::Thresholds = super::$unsigned::Thresholds {
      karatsuba: 4,
      square_karatsuba: 4,
      low_product: 4,
      toom4: 64,
      square_toom4: 64,
      toom3: 32,
      square_toom3: 32,
      division_halves: 4,
      hensel_halves: 4,
      whole_inverse: 4,
      gcd_long: 8,
      gcdext_long: 7,
      hgcd: 4,
      matrix_strassen: 2,
    };

    /// Exercises signed `inv_mod_in` and negative-exponent `pow_mod_in` under lowered half-GCD
    /// thresholds in 24 limbs on exact-need `Limb::MAX`-filled and zero-filled slices across
    /// positive and negative bases and moduli (including constructed half-GCD ties).
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn signed_modular_hgcd_in_exact_working_space() {
      const N: usize = 24;
      let mut rng = Rng(0x7a3c_5164);
      let t = LOWERED_SIGNED_HGCD;
      let exp_m1 = [Limb::MAX; N];
      let exp_m5 = limbs::<N>(-5);

      let mut pairs: Vec<([Limb; N], [Limb; N])> = Vec::new();
      let draws = if cfg!(miri) { 3 } else { 14 };
      for i in 0..draws {
        let mut base = rng.signed::<N>();
        let mut modulus = rng.signed::<N>();
        if is_zero(&base) {
          base[0] = 3.min(Limb::MAX);
        }
        if is_zero(&modulus) || mag_slice(&modulus).len < t.gcdext_long {
          modulus[t.gcdext_long + (i % 6)] = (HIGH >> 1).max(1);
        }
        if i % 2 == 0 {
          modulus[0] |= 1;
        }
        pairs.push((base, modulus));
      }

      // Constructed signed tie pair `(3 * g, -2 * g)` and `(-8 * g, -5 * g)` with `|g|` of 8 limbs.
      let mut g_pos: [Limb; N] = [0; N];
      g_pos[0] = 5.min(Limb::MAX);
      g_pos[7] = 3.min(Limb::MAX);
      let big_g = bigint::from_limbs(&g_pos, true);
      for (cb, cm) in [(3i8, -2i8), (-3, 2), (-8, -5), (5, -8)] {
        if let (Some(b_l), Some(m_l)) = (
          bigint::to_limbs_of::<Limb, N>(&(&big_g * cb), true),
          bigint::to_limbs_of::<Limb, N>(&(&big_g * cm), true),
        ) {
          pairs.push((b_l, m_l));
        }
      }

      for (a, m) in &pairs {
        let (ma, mm) = (mag_slice(a), mag_slice(m));
        if ma.len == 0 || mm.len == 0 || mm.is_one() {
          continue;
        }
        let big_a = bigint::from_limbs(a, true);
        let big_m = bigint::from_limbs(m, true);
        let m_abs = if big_m < BigInt::ZERO { -&big_m } else { big_m };
        let expected_inv = big_inverse(&big_a, &m_abs);
        let need_inv = super::$unsigned::inv_mod_need(ma.len, mm.len, t);
        for fill in [Limb::MAX, 0] {
          let mut work = vec![fill; need_inv];
          let got = inv_mod_in(a, m, &mut work, t);
          assert_eq!(got.map(|v| bigint::from_limbs(&v, true)), expected_inv);
        }
        let t_bits = lowest_one(m).unwrap_or(0);
        for e in [&exp_m1, &exp_m5] {
          let me = mag_slice(e);
          let big_e = bigint::from_limbs(e, true);
          let expected_pow = big_power(&big_a, &big_e, &m_abs);
          let cap = super::$unsigned::table_arrays(N).saturating_mul(N);
          let need_pow = pow_mod_need(ma, me, mm, t_bits, cap, t);
          for fill in [Limb::MAX, 0] {
            let mut work = vec![fill; need_pow];
            let got_pow = pow_mod_in(a, e, m, cap, &mut work, t);
            assert_eq!(got_pow.map(|v| bigint::from_limbs(&v, true)), expected_pow);
          }
        }
      }
    }

    /// Two's complement of `magnitude` in one more limb, which `mag_slice` reads back as a
    /// negative value of that magnitude.
    fn negated(magnitude: &[Limb]) -> Vec<Limb> {
      let mut limbs: Vec<Limb> = magnitude.iter().map(|&limb| !limb).collect();
      limbs.push(Limb::MAX);
      for limb in &mut limbs {
        let (sum, carry) = limb.overflowing_add(1);
        *limb = sum;
        if !carry {
          break;
        }
      }
      limbs
    }

    /// The view of `limbs` as a magnitude of `len` limbs, read through two's complement if
    /// `negative`.
    fn view(limbs: &[Limb], negative: bool, len: usize) -> super::$unsigned::MagSlice<'_> {
      let first_nz = if negative {
        limbs.iter().position(|&limb| limb != 0).unwrap_or(0)
      } else {
        0
      };
      super::$unsigned::MagSlice {
        limbs,
        neg: negative,
        first_nz,
        len,
      }
    }

    /// Checks the working space of the arithmetic modulo a modulus of either sign against the
    /// closed-form bounds and the arrays of the storage up to 1024 limbs (64 under Miri), and
    /// strided to 8192 limbs.
    #[test]
    fn signed_modular_within_its_bound() {
      let t = super::$unsigned::THRESHOLDS;
      assert_eq!(mul_mod_bound(0, t), 0);
      assert_eq!(mul_mod_arrays(0), 0);
      let widest = if cfg!(miri) { 64 } else { 1024 };
      let mut widths: Vec<usize> = (1..=widest).collect();
      if !cfg!(miri) {
        if bigint::tier().is_full() {
          widths.extend((1024..=8192).step_by(37));
        }
        widths.extend([283, 329, 566, 658, 1024, 2048, 8192]);
        widths.sort_unstable();
        widths.dedup();
      }
      for n in widths {
        let mm_bound = mul_mod_bound(n, t);
        let am_bound = super::$unsigned::add_mod_bound(n, t);
        let pm_bound = super::$unsigned::pow_mod_bound(n, t);
        assert!(mm_bound <= mul_mod_arrays(n).saturating_mul(n), "mul_mod arrays {n}");
        let cap = super::$unsigned::table_arrays(n).saturating_mul(n);
        let ones = vec![1 as Limb; n];
        let minus_ones = negated(&ones);
        let operand = |negative: bool| {
          if negative {
            view(&minus_ones, true, n)
          } else {
            view(&ones, false, n)
          }
        };
        for mn in [1, 2, n / 2, n.saturating_sub(t.division_halves), n] {
          if mn == 0 || mn > n {
            continue;
          }
          let mod_bits = B * mn as u32;
          for t_bits in [0, 1, mod_bits / 2, mod_bits - 2, mod_bits - 1] {
            // All ones from bit `t_bits` up.
            let modulus: Vec<Limb> = (0..mn as u32)
              .map(|i| {
                let low = i * B;
                if low + B <= t_bits {
                  0
                } else if low < t_bits {
                  Limb::MAX << (t_bits - low)
                } else {
                  Limb::MAX
                }
              })
              .collect();
            let minus_modulus = negated(&modulus);
            for negative_modulus in [false, true] {
              let mm = if negative_modulus {
                view(&minus_modulus, true, mn)
              } else {
                view(&modulus, false, mn)
              };
              for (lhs_negative, rhs_negative) in [(false, false), (true, false), (true, true)] {
                let (ml, mr) = (operand(lhs_negative), operand(rhs_negative));
                if mn >= 2 {
                  let need = mul_mod_need(ml, mr, mn, n, t);
                  assert!(need <= mm_bound, "mul_mod need n={n} mn={mn}");
                }
                let need = add_mod_need(ml, mr, mm, t);
                assert!(need <= am_bound, "add_mod need n={n} mn={mn}");
              }
              for exp_bits in [1, 2, 3, 17, B * n as u32] {
                let exp: Vec<Limb> = (0..exp_bits.div_ceil(B))
                  .map(|i| {
                    let left = exp_bits - i * B;
                    if left >= B { Limb::MAX } else { Limb::MAX >> (B - left) }
                  })
                  .collect();
                let minus_exp = negated(&exp);
                let exp_len = exp.len();
                for negative_exp in [false, true] {
                  let me = if negative_exp {
                    view(&minus_exp, true, exp_len)
                  } else {
                    view(&exp, false, exp_len)
                  };
                  for negative_base in [false, true] {
                    let mb = operand(negative_base);
                    let need = pow_mod_need(mb, me, mm, t_bits, cap, t);
                    assert!(
                      need <= pm_bound,
                      "pow_mod need n={n} mn={mn} t_bits={t_bits} exp_bits={exp_bits}"
                    );
                  }
                }
              }
            }
          }
        }
      }
    }
  };
  // The tests of the bit operations, which every instance shares, after the imports of its arm:
  // `$signed` is whether the layer reads the limbs in two's complement, and `$cast` the function
  // that reads its values with the other sign.
  (@bits $signed:literal, $cast:ident) => {
    use crate::bigint::model;

    /// Checks every function of a width of the layer that the bit operations use on `p`, a pattern
    /// of its width held in `N` limbs, against the bit model: the queries, the reversal and the
    /// cast to the other sign, at each amount of `amounts` the rotations, the shifts and the bit
    /// at that index, read, set and cleared, and the operations on two values with `q`, a pattern
    /// of the same width.
    fn check_bits<const N: usize>(p: &[bool], q: &[bool], amounts: &[u32]) {
      let width = model::width(p);
      let limbs = |pattern: &[bool]| bigint::limbs_of_pattern::<Limb, N>(pattern, $signed);
      let (x, y) = (limbs(p), limbs(q));
      let text = || model::text(p);
      let pair = || (model::text(p), model::text(q));
      assert_eq!(and(&x, &y), limbs(&model::and(p, q)), "{:?}", pair());
      assert_eq!(or(&x, &y), limbs(&model::or(p, q)), "{:?}", pair());
      assert_eq!(xor(&x, &y), limbs(&model::xor(p, q)), "{:?}", pair());
      assert_eq!(not_bits(&x, width), limbs(&model::not(p)), "!{}", text());
      assert_eq!(
        count_ones_bits(&x, width),
        model::count_ones(p),
        "{}",
        text()
      );
      assert_eq!(
        [
          leading_zeros_bits(&x, width),
          trailing_zeros_bits(&x, width),
          leading_ones_bits(&x, width),
          trailing_ones_bits(&x, width),
        ],
        [
          model::leading_zeros(p),
          model::trailing_zeros(p),
          model::leading_ones(p),
          model::trailing_ones(p),
        ],
        "{}",
        text()
      );
      let (highest, lowest) = (model::highest_one(p), model::lowest_one(p));
      assert_eq!(
        (highest_one_bits(&x, width), lowest_one(&x)),
        (highest, lowest),
        "{}",
        text()
      );
      assert_eq!(
        (
          isolate_highest_one_bits(&x, width),
          isolate_lowest_one_bits(&x, width)
        ),
        (
          limbs(&model::only(width, highest)),
          limbs(&model::only(width, lowest))
        ),
        "{}",
        text()
      );
      assert_eq!(
        reverse_bits_bits(&x, width),
        limbs(&model::reverse(p)),
        "{}",
        text()
      );
      assert_eq!(
        $cast(&x, width),
        bigint::limbs_of_pattern::<Limb, N>(p, !$signed),
        "{}",
        text()
      );
      for &n in amounts {
        assert_eq!(
          (rotate_left_bits(&x, n, width), rotate_right_bits(&x, n, width)),
          (
            limbs(&model::rotate_left(p, n)),
            limbs(&model::rotate_right(p, n))
          ),
          "{} rotated by {n}",
          text()
        );
        let (left, left_overflow) = model::overflowing_shl(p, n);
        let (right, right_overflow) = model::overflowing_shr(p, n, $signed);
        assert_eq!(
          (
            overflowing_shl_bits(&x, n, width),
            overflowing_shr_bits(&x, n, width)
          ),
          (
            (limbs(&left), left_overflow),
            (limbs(&right), right_overflow)
          ),
          "{} shifted by {n}",
          text()
        );
        assert_eq!(
          (
            unbounded_shl_bits(&x, n, width),
            unbounded_shr_bits(&x, n, width)
          ),
          (limbs(&model::shl(p, n)), limbs(&model::shr(p, n, $signed))),
          "{} shifted by {n}",
          text()
        );
        assert_eq!(
          (shl_exact_bits(&x, n, width), shr_exact_bits(&x, n, width)),
          (
            model::shl_exact(p, n, $signed).map(|shifted| limbs(&shifted)),
            model::shr_exact(p, n, $signed).map(|shifted| limbs(&shifted))
          ),
          "{} shifted exactly by {n}",
          text()
        );
        assert_eq!(bit(&x, n, width), model::bit(p, n), "bit {n} of {}", text());
        for set in [false, true] {
          assert_eq!(
            with_bit(&x, n, set, width),
            model::with_bit(p, n, set).map(|changed| limbs(&changed)),
            "bit {n} of {} set to {set}",
            text()
          );
        }
      }
    }

    /// Checks the functions of a width of `N` limbs against the bit model at each width of
    /// `widths`, or under Miri at 0, 1, `B` and `B * N` bits, and each pattern of
    /// `bigint::bit_patterns_by` cut to the width, or the patterns of `model::few_patterns`, and
    /// the functions of whole limbs at every shift up to `B * N + 1`, or under Miri at the amounts
    /// of the width and next to each multiple of `B`.
    fn bits_against_the_model<const N: usize>() {
      let tier = bigint::tier();
      let top = B * N as u32;
      let mut widths = if tier.is_miri() {
        vec![0, 1, B, top]
      } else {
        widths::<N>()
      };
      widths.retain(|&width| width <= top);
      widths.sort_unstable();
      widths.dedup();
      // Every index of up to 256 bits in an optimized build.
      let reduced = !tier.is_full() || top > 256;
      let patterns: Vec<[Limb; N]> = if tier.is_miri() {
        Vec::new()
      } else {
        bigint::bit_patterns_by(&widths, reduced)
      };
      // The patterns of `width` bits, without the duplicates that cutting makes.
      let patterns_of = |width: u32| -> Vec<Vec<bool>> {
        let mut cut: Vec<Vec<bool>> = if tier.is_miri() {
          model::few_patterns(width, B)
        } else {
          patterns
            .iter()
            .map(|pattern| bigint::pattern_of_limbs(pattern, width))
            .collect()
        };
        cut.sort_unstable();
        cut.dedup();
        cut
      };
      for &width in &widths {
        let amounts = bigint::bit_amounts(B, width);
        let cut = patterns_of(width);
        for (k, p) in cut.iter().enumerate() {
          check_bits::<N>(p, &cut[(k + 1) % cut.len()], &amounts);
        }
      }
      let shifts: Vec<u32> = if tier.is_miri() {
        let mut shifts = bigint::bit_amounts(B, top);
        for k in 1..=N as u32 {
          shifts.extend([B * k - 1, B * k, B * k + 1]);
        }
        shifts.sort_unstable();
        shifts.dedup();
        shifts
      } else {
        (0..=top + 1).collect()
      };
      for p in patterns_of(top) {
        check_whole_limbs::<N>(&p, &shifts);
      }
    }

    /// The functions of a width that the bit operations use, and the shifts of whole limbs,
    /// against the bit model, at no limbs to three, and in an optimized build also four and eight;
    /// under Miri, which runs many narrow limbs slowly, at no limbs, one and three, or two of 128
    /// bits.
    #[test]
    fn bits_match_the_bit_model() {
      let tier = bigint::tier();
      bits_against_the_model::<0>();
      bits_against_the_model::<1>();
      if !tier.is_miri() || B == 128 {
        bits_against_the_model::<2>();
      }
      if !tier.is_miri() || B < 128 {
        bits_against_the_model::<3>();
      }
      if tier.is_full() {
        bits_against_the_model::<4>();
        bits_against_the_model::<8>();
      }
    }
  };
  // The tests of the parser, which every instance shares, after the helpers of its arm,
  // `decimal_text` and `boundary_texts`: `$signed` is whether the layer reads the limbs in two's
  // complement.
  (@text $signed:literal) => {
    use core::num::IntErrorKind;
    use std::string::String;

    /// `value`, which fits `N` limbs, in two's complement, written without an allocation.
    fn limbs_of_value<const N: usize>(value: i128) -> [Limb; N] {
      core::array::from_fn(|i| {
        let shift = B as usize * i;
        if shift < 128 {
          (value >> shift) as Limb
        } else if value < 0 {
          Limb::MAX
        } else {
          0
        }
      })
    }

    /// Checks `from_str_radix_bits` of `N` limbs at `bits` bits, at most 127, against
    /// `bigint::parse`, the model of the native parser, at each text of `texts` and at the texts
    /// of `bigint::limit_texts`, in each radix of `bigint::parse_radixes`.
    fn parse_against_the_model<const N: usize>(bits: u32, texts: &[Vec<u8>]) {
      for &radix in bigint::parse_radixes() {
        let limits = bigint::limit_texts(bits, $signed, radix);
        for text in texts.iter().chain(&limits) {
          assert_eq!(
            from_str_radix_bits::<N>(text, radix, bits).map_err(|error| *error.kind()),
            bigint::parse(text, radix, bits, $signed).map(limbs_of_value::<N>),
            "{} in radix {radix} at {bits} bits",
            String::from_utf8_lossy(text)
          );
        }
      }
    }

    /// Checks `from_str_radix_bits` of `N` limbs at `bits` bits, above 127, at the decimal text of
    /// each pattern of the width, of `bigint::bit_patterns_by` cut to the width at the indexes that
    /// the tier takes or under Miri of `model::few_patterns`, read unsigned or in two's
    /// complement: the text parses back, also after two leading zeros and, for a value that is not
    /// negative, after `+`, and followed by `x` it is `InvalidDigit`. The texts of
    /// `boundary_texts` reach the limits and pass them.
    fn parse_round_trips<const N: usize>(bits: u32) {
      let tier = bigint::tier();
      let mut patterns: Vec<Vec<bool>> = if tier.is_miri() {
        bigint::model::few_patterns(bits, B)
      } else {
        bigint::bit_patterns_by::<Limb, N>(&[bits], !tier.is_full())
          .iter()
          .map(|limbs| bigint::pattern_of_limbs(limbs, bits))
          .collect()
      };
      patterns.sort_unstable();
      patterns.dedup();
      for p in &patterns {
        let value = bigint::limbs_of_pattern::<Limb, N>(p, $signed);
        let text = decimal_text(&value);
        let (sign, digits) = match text.split_first() {
          Some((b'-', digits)) => (&b"-"[..], digits),
          _ => (&b""[..], &text[..]),
        };
        let mut forms = vec![text.clone(), [sign, b"00", digits].concat()];
        if sign.is_empty() {
          forms.push([&b"+"[..], digits].concat());
        }
        for form in &forms {
          assert_eq!(
            from_str_radix_bits::<N>(form, 10, bits),
            Ok(value),
            "{} at {bits} bits",
            String::from_utf8_lossy(form)
          );
        }
        let junk = [&text[..], b"x"].concat();
        assert_eq!(
          from_str_radix_bits::<N>(&junk, 10, bits).map_err(|error| *error.kind()),
          Err(IntErrorKind::InvalidDigit),
          "{} at {bits} bits",
          String::from_utf8_lossy(&junk)
        );
      }
      for (text, expected) in boundary_texts::<N>(bits) {
        assert_eq!(
          from_str_radix_bits::<N>(&text, 10, bits).map_err(|error| *error.kind()),
          expected,
          "{} at {bits} bits",
          String::from_utf8_lossy(&text)
        );
      }
    }

    /// Checks `from_str_radix_bits` of `N` limbs at each width of `widths`: against the model up
    /// to 127 bits, at each text of `texts`, and by round trips above.
    fn parse_at_widths<const N: usize>(widths: &[u32], texts: &[Vec<u8>]) {
      for &bits in widths {
        if bits <= 127 {
          parse_against_the_model::<N>(bits, texts);
        } else {
          parse_round_trips::<N>(bits);
        }
      }
    }

    /// `from_str_radix_bits` gives what the native parser gives at the width, against its model up
    /// to 127 bits, at the texts of `bigint::parse_texts` and next to the limits, in no limbs and
    /// at the widths of one and two limbs, and in an optimized build also three, and above 127
    /// bits by round trips of decimal texts and at the limits. Under Miri, in no limbs and at 0, 1
    /// and `B` bits in one limb.
    #[test]
    fn parsing_matches_the_native_parser() {
      let tier = bigint::tier();
      let texts = bigint::parse_texts();
      parse_against_the_model::<0>(0, &texts);
      if tier.is_miri() {
        parse_at_widths::<1>(&[0, 1, B], &texts);
        return;
      }
      parse_at_widths::<1>(&widths::<1>(), &texts);
      parse_at_widths::<2>(&widths::<2>(), &texts);
      if tier.is_full() {
        parse_at_widths::<3>(&widths::<3>(), &texts);
      }
    }
  };
  // The tests of the byte functions, which every instance shares, after the helpers of its arm and
  // of `@bits`, with `byte_at` and `write_bytes` of the lower layer in scope: `$signed` is whether
  // the layer reads the limbs in two's complement.
  (@bytes $signed:literal) => {
    /// Checks the byte functions of `N` limbs on `p`, a pattern of a width, read in two's
    /// complement if `$signed`, against the bit model: the writer at no bytes, one, the bytes of
    /// the width and those of the limbs, in both orders, the byte at each index of the limbs, the
    /// readers at each slice of `bigint::byte_slices`, least significant byte first and reversed,
    /// and at a width of whole bytes their reversal. Wherever the checked reader returns a value,
    /// the wrapping reader returns it too.
    fn check_bytes<const N: usize>(p: &[bool]) {
      let width = model::width(p);
      let text = || model::text(p);
      let limbs = |pattern: &[bool]| bigint::limbs_of_pattern::<Limb, N>(pattern, $signed);
      let x = limbs(p);
      // The bytes of the limbs, which hold the value extended by zeros or copies of its sign.
      let size = (B / 8) as usize * N;
      let storage = model::le_bytes(p, size, $signed);
      let mut lengths = vec![0, 1, (width as usize).div_ceil(8), size];
      lengths.retain(|&len| len <= size);
      lengths.sort_unstable();
      lengths.dedup();
      for len in lengths {
        let (mut little, mut big) = (vec![0; len], vec![0; len]);
        write_bytes(&x, &mut little, false);
        write_bytes(&x, &mut big, true);
        let low = storage[..len].to_vec();
        let reversed: Vec<u8> = low.iter().rev().copied().collect();
        assert_eq!((little, big), (low, reversed), "{} in {len} bytes", text());
      }
      for (index, &byte) in storage.iter().enumerate() {
        assert_eq!(byte_at(&x, index), byte, "byte {index} of {}", text());
      }
      for slice in bigint::byte_slices(p, $signed) {
        let q = model::of_le_bytes(&slice);
        let checked = model::fit(&q, width, $signed).map(|r| limbs(&r));
        let wrapped = limbs(&model::wrap(&q, width, $signed));
        let reversed: Vec<u8> = slice.iter().rev().copied().collect();
        let reads = [
          (
            checked_read_bytes::<N>(&slice, false, width),
            wrapping_read_bytes::<N>(&slice, false, width),
          ),
          (
            checked_read_bytes::<N>(&reversed, true, width),
            wrapping_read_bytes::<N>(&reversed, true, width),
          ),
        ];
        assert_eq!(reads, [(checked, wrapped); 2], "{slice:x?} at {width} bits");
        for (checked, wrapped) in reads {
          if let Some(value) = checked {
            assert_eq!(wrapped, value, "{slice:x?} at {width} bits");
          }
        }
      }
      if width % 8 == 0 {
        assert_eq!(
          swap_bytes_bits(&x, width),
          limbs(&model::swap_bytes(p)),
          "{}",
          text()
        );
      }
    }

    /// Checks the byte functions of `N` limbs against the bit model at each width of `widths`,
    /// and at 8 and `B * N - 8` bits, whole bytes that are no multiple of a limb wider than a
    /// byte, at each pattern of `bigint::bit_patterns_by` cut to the width, at every index up to
    /// 32 bits in an optimized build and at the reduced indexes otherwise; or under Miri at 0, 1,
    /// 8 and `B` bits and the patterns of `model::few_patterns`.
    fn bytes_against_the_model<const N: usize>() {
      let tier = bigint::tier();
      let top = B * N as u32;
      let mut widths = if tier.is_miri() {
        vec![0, 1, 8, B]
      } else {
        let mut widths = widths::<N>();
        widths.extend([8, top.saturating_sub(8)]);
        widths
      };
      widths.retain(|&width| width <= top);
      widths.sort_unstable();
      widths.dedup();
      let reduced = !tier.is_full() || top > 32;
      let patterns: Vec<[Limb; N]> = if tier.is_miri() {
        Vec::new()
      } else {
        bigint::bit_patterns_by(&widths, reduced)
      };
      for &width in &widths {
        let mut cut: Vec<Vec<bool>> = if tier.is_miri() {
          model::few_patterns(width, B)
        } else {
          patterns
            .iter()
            .map(|pattern| bigint::pattern_of_limbs(pattern, width))
            .collect()
        };
        cut.sort_unstable();
        cut.dedup();
        for p in &cut {
          check_bytes::<N>(p);
        }
      }
    }

    /// The byte functions against the bit model at no limbs to two, and in an optimized build
    /// also three; under Miri at no limbs and one.
    #[test]
    fn bytes_match_the_bit_model() {
      let tier = bigint::tier();
      bytes_against_the_model::<0>();
      bytes_against_the_model::<1>();
      if !tier.is_miri() {
        bytes_against_the_model::<2>();
      }
      if tier.is_full() {
        bytes_against_the_model::<3>();
      }
    }
  };
  // The tests of the words, which every instance shares, after the helpers of its arm and of
  // `@bits`: `$signed` is whether the layer reads the limbs in two's complement, and `$core` the
  // sealed storage trait of that sign, whose `from_words` makes the limbs of words.
  (@words $signed:literal, $core:ident) => {
    use crate::{layout::Token, width::$core};

    /// A word beyond the words of the limbs, which `from_words` never reads.
    const JUNK: u64 = 0xa5a5_a5a5_a5a5_a5a5;

    /// Checks the words of `N` limbs on `p`, a pattern of a width, read in two's complement if
    /// `$signed`, against the bit model: `word` at every index of the limbs and at the two beyond
    /// them, which are zeros or copies of the sign; `from_words` of those words at the width,
    /// which gives the limbs back; and `from_words` at each width of `widths`, which reduces the
    /// value to it, whatever the words beyond the limbs hold.
    fn check_words<const N: usize>(p: &[bool], widths: &[u32]) {
      let text = || model::text(p);
      let x = bigint::limbs_of_pattern::<Limb, N>(p, $signed);
      let count = (B as usize * N).div_ceil(64);
      for index in 0..count + 2 {
        assert_eq!(
          word(&x, index),
          model::word(p, index, $signed),
          "word {index} of {}",
          text()
        );
      }
      let words = |index: usize| word(&x, index);
      assert_eq!(
        <[Limb; N] as $core>::from_words(words, model::width(p), Token::new()),
        x,
        "{}",
        text()
      );
      let junk = |index: usize| if index < count { word(&x, index) } else { JUNK };
      for &bits in widths {
        let wrapped = bigint::limbs_of_pattern::<Limb, N>(&model::wrap(p, bits, $signed), $signed);
        assert_eq!(
          (
            <[Limb; N] as $core>::from_words(words, bits, Token::new()),
            <[Limb; N] as $core>::from_words(junk, bits, Token::new()),
          ),
          (wrapped, wrapped),
          "{} at {bits} bits",
          text()
        );
      }
    }

    /// Checks the words of `N` limbs against the bit model at each width of `widths::<N>()`, at
    /// each pattern of `bigint::bit_patterns_by` cut to the width, at every index in an optimized
    /// build and at the reduced indexes otherwise; or under Miri at 0, 1 and `B * N` bits and the
    /// patterns of `model::few_patterns`.
    fn words_against_the_model<const N: usize>() {
      let tier = bigint::tier();
      let top = B * N as u32;
      let mut widths = if tier.is_miri() {
        vec![0, 1, top]
      } else {
        widths::<N>()
      };
      widths.retain(|&width| width <= top);
      widths.sort_unstable();
      widths.dedup();
      let patterns: Vec<[Limb; N]> = if tier.is_miri() {
        Vec::new()
      } else {
        bigint::bit_patterns_by(&widths, !tier.is_full())
      };
      for &width in &widths {
        let mut cut: Vec<Vec<bool>> = if tier.is_miri() {
          model::few_patterns(width, B)
        } else {
          patterns
            .iter()
            .map(|pattern| bigint::pattern_of_limbs(pattern, width))
            .collect()
        };
        cut.sort_unstable();
        cut.dedup();
        for p in &cut {
          check_words::<N>(p, &widths);
        }
      }
    }

    /// The words of the limbs, and the limbs of words, against the bit model at no limbs to three;
    /// under Miri at no limbs to two.
    #[test]
    fn words_match_the_bit_model() {
      words_against_the_model::<0>();
      words_against_the_model::<1>();
      words_against_the_model::<2>();
      if !bigint::tier().is_miri() {
        words_against_the_model::<3>();
      }
    }
  };
  // The tests of the readers of slices of limbs, which every instance shares, after the helpers of
  // its arm and of `@bits`, with `checked_read_bytes` and `wrapping_read_bytes` of the layer in
  // scope: `$signed` is whether the layer reads the limbs in two's complement. Each number of limbs
  // checks in instantiations of its own, whose frames hold the values of that number of limbs
  // alone: the generic functions are `#[inline(never)]`, since an optimized build would inline a
  // function that has one call site, which would put them all in the frame of the test.
  (@limbs $signed:literal) => {
    /// The pattern of the bound of the range of `bits` bits that an integer outside it passes, read
    /// in two's complement if `$signed`: the smallest value if `negative`, and the largest
    /// otherwise.
    fn bound(bits: u32, negative: bool) -> Vec<bool> {
      model::pattern(bits, |i| match ($signed, negative) {
        (false, _) => true,
        // The sign bit alone, or every bit below it.
        (true, negative) => (i + 1 == bits) == negative,
      })
    }

    /// Checks the readers of slices of limbs into `N` limbs on `p`, a pattern of a width, read in
    /// two's complement if `$signed`, against the bit model, at each slice of
    /// `bigint::limb_slices`: the checked reader, the wrapping one, which returns the value of the
    /// checked one wherever that returns one, and the saturating one, which returns the bound of
    /// the range that the integer passes; and the checked and the wrapping readers against the
    /// readers of bytes at the bytes of the slice, least significant first.
    #[inline(never)]
    fn check_limbs<const N: usize>(p: &[bool]) {
      let width = model::width(p);
      let limbs = |pattern: &[bool]| bigint::limbs_of_pattern::<Limb, N>(pattern, $signed);
      for slice in bigint::limb_slices::<Limb>(p, $signed, N) {
        let q = bigint::pattern_of_limbs(&slice, B * slice.len() as u32);
        let checked = model::fit(&q, width, $signed).map(|r| limbs(&r));
        let wrapped = limbs(&model::wrap(&q, width, $signed));
        let negative = $signed && model::sign(&q);
        let saturated = checked.unwrap_or_else(|| limbs(&bound(width, negative)));
        let reads = (
          checked_read_limbs::<N>(&slice, width),
          wrapping_read_limbs::<N>(&slice, width),
          saturating_read_limbs::<N>(&slice, width),
        );
        assert_eq!(
          reads,
          (checked, wrapped, saturated),
          "{slice:x?} at {width} bits"
        );
        if let Some(value) = reads.0 {
          assert_eq!(reads.1, value, "{slice:x?} at {width} bits");
        }
        let bytes = bigint::bytes_of_limbs(&slice);
        assert_eq!(
          (reads.0, reads.1),
          (
            checked_read_bytes::<N>(&bytes, false, width),
            wrapping_read_bytes::<N>(&bytes, false, width),
          ),
          "{slice:x?} at {width} bits"
        );
      }
    }

    /// Checks the readers of slices of limbs into `N` limbs against the bit model at each width of
    /// `widths::<N>()`, at each pattern of `bigint::bit_patterns_by` cut to the width, at every
    /// index up to 32 bits in an optimized build and at the reduced indexes otherwise; or under
    /// Miri at 0, 1 and `B * N` bits and the patterns of `model::few_patterns`.
    #[inline(never)]
    fn limbs_against_the_model<const N: usize>() {
      let tier = bigint::tier();
      let top = B * N as u32;
      let mut widths = if tier.is_miri() {
        vec![0, 1, top]
      } else {
        widths::<N>()
      };
      widths.retain(|&width| width <= top);
      widths.sort_unstable();
      widths.dedup();
      let reduced = !tier.is_full() || top > 32;
      let patterns: Vec<[Limb; N]> = if tier.is_miri() {
        Vec::new()
      } else {
        bigint::bit_patterns_by(&widths, reduced)
      };
      for &width in &widths {
        let mut cut: Vec<Vec<bool>> = if tier.is_miri() {
          model::few_patterns(width, B)
        } else {
          patterns
            .iter()
            .map(|pattern| bigint::pattern_of_limbs(pattern, width))
            .collect()
        };
        cut.sort_unstable();
        cut.dedup();
        for p in &cut {
          check_limbs::<N>(p);
        }
      }
    }

    /// The readers of slices of limbs against the bit model into no limbs to two, and in an
    /// optimized build also three; under Miri into no limbs and one.
    #[test]
    fn limb_slices_match_the_bit_model() {
      let tier = bigint::tier();
      limbs_against_the_model::<0>();
      limbs_against_the_model::<1>();
      if !tier.is_miri() {
        limbs_against_the_model::<2>();
      }
      if tier.is_full() {
        limbs_against_the_model::<3>();
      }
    }
  };
  // The tests of the comparisons with the integers of 128 bits, which every instance shares, after
  // the helpers of its arm and of `@bits`: `$signed` is whether the layer reads the limbs in two's
  // complement. Each number of limbs checks in instantiations of its own, whose generic functions
  // are `#[inline(never)]` for the reason of `@limbs`.
  (@compare $signed:literal) => {
    /// Checks `compare_u128` and `compare_i128` of `N` limbs on `p`, a pattern of `B * N` bits,
    /// read in two's complement if `$signed`, against the bit model, with integers of 128 bits read
    /// unsigned and in two's complement: zero, one, every bit, the top bit alone, every bit below
    /// it, the largest value of 64 bits and the next one, and the low 128 bits of the value and the
    /// integers next to them.
    #[inline(never)]
    fn check_compare<const N: usize>(p: &[bool]) {
      let x = bigint::limbs_of_pattern::<Limb, N>(p, $signed);
      let low = model::to_u128(&model::wrap(p, 128, $signed));
      let others = [
        0,
        1,
        u128::MAX,
        1 << 127,
        u128::MAX >> 1,
        u128::from(u64::MAX),
        1 << 64,
        low.wrapping_sub(1),
        low,
        low.wrapping_add(1),
      ];
      for rhs in others {
        let q = model::of_u128(rhs, 128);
        assert_eq!(
          (compare_u128(&x, rhs), compare_i128(&x, rhs as i128)),
          (
            model::cmp(p, $signed, &q, false),
            model::cmp(p, $signed, &q, true),
          ),
          "{} and {rhs:#x}",
          model::text(p)
        );
      }
    }

    /// Checks the comparisons of `N` limbs with the integers of 128 bits against the bit model, at
    /// the patterns of `bigint::bit_patterns_by` of `B * N` bits, at every index in an optimized
    /// build and otherwise at the reduced indexes, which include those next to 127 and 128 bits;
    /// or under Miri at the patterns of `model::few_patterns`.
    #[inline(never)]
    fn compare_against_the_model<const N: usize>() {
      let tier = bigint::tier();
      let top = B * N as u32;
      let patterns: Vec<Vec<bool>> = if tier.is_miri() {
        model::few_patterns(top, B)
      } else {
        bigint::bit_patterns_by::<Limb, N>(&[127, 128], !tier.is_full())
          .iter()
          .map(|limbs| bigint::pattern_of_limbs(limbs, top))
          .collect()
      };
      for p in &patterns {
        check_compare::<N>(p);
      }
    }

    /// The comparisons with the integers of 128 bits against the bit model at no limbs to three;
    /// under Miri at no limbs to two.
    #[test]
    fn comparisons_with_128_bits_match_the_bit_model() {
      compare_against_the_model::<0>();
      compare_against_the_model::<1>();
      compare_against_the_model::<2>();
      if !bigint::tier().is_miri() {
        compare_against_the_model::<3>();
      }
    }
  };
  // The tests of the floats, which every instance shares, after the helpers of its arm and of
  // `@bits`: `$signed` is whether the layer reads the limbs in two's complement. Each `N` checks in
  // a function of its own, which is never inlined: an optimized build would inline a function that
  // has one call site, and the frame of the test would hold those of every `N`.
  (@float $signed:literal) => {
    use crate::{
      bigint::floats::{self, TestFloat},
      int::float::FloatFormat,
    };

    /// Checks the float bits of `N` limbs on `p`, a pattern of `B * N` bits read in two's
    /// complement if `$signed`, against `floats::float_of_pattern`: what `as` gives up to 128 bits,
    /// and above them the rounding to odd in 64 bits, for `f64` and `f32`.
    fn check_float_bits<const N: usize>(p: &[bool]) {
      let x = bigint::limbs_of_pattern::<Limb, N>(p, $signed);
      assert_eq!(
        (float_bits(&x, FloatFormat::F64), float_bits(&x, FloatFormat::F32)),
        (
          floats::float_of_pattern::<f64>(p, $signed).to_raw(),
          floats::float_of_pattern::<f32>(p, $signed).to_raw(),
        ),
        "{}",
        model::text(p)
      );
    }

    /// Checks the float bits of `N` limbs against the model: at every pattern of up to 16 bits,
    /// or under Miri every 61st; above 16 bits at the patterns of `bigint::bit_patterns_by` next
    /// to the precisions of the floats and to the widths of the native integers, at every index in
    /// an optimized build and at the reduced indexes otherwise, at the patterns that the floats
    /// round at a tie and those next to them, and at random patterns, as many as the tier takes;
    /// or under Miri at the patterns of `model::few_patterns`.
    #[inline(never)]
    fn float_bits_against_the_model<const N: usize>() {
      let tier = bigint::tier();
      let top = B * N as u32;
      let mut patterns: Vec<Vec<bool>> = if top <= 16 {
        let step = if tier.is_miri() { 61 } else { 1 };
        (0..1u128 << top)
          .step_by(step)
          .map(|value| model::of_u128(value, top))
          .collect()
      } else if tier.is_miri() {
        model::few_patterns(top, B)
      } else {
        bigint::bit_patterns_by::<Limb, N>(&[24, 25, 53, 54, 64, 65, 128, 129], !tier.is_full())
          .iter()
          .map(|limbs| bigint::pattern_of_limbs(limbs, top))
          .collect()
      };
      if !tier.is_miri() && top > 16 {
        patterns.extend(floats::tie_patterns(top));
        let random = if tier.is_full() { 4096 } else { 64 };
        patterns.extend(floats::random_patterns(top, random, u64::from(top)));
      }
      for p in &patterns {
        check_float_bits::<N>(p);
      }
    }

    /// The float bits of no limbs to three, and under Miri of no limbs to two.
    #[test]
    fn float_bits_match_the_model() {
      float_bits_against_the_model::<0>();
      float_bits_against_the_model::<1>();
      float_bits_against_the_model::<2>();
      if !bigint::tier().is_miri() {
        float_bits_against_the_model::<3>();
      }
    }

    /// Checks the placement of the rounded integers of `floats::rounded_samples` into `N` limbs at
    /// each width of `widths::<N>()` against the bit model, read in two's complement if `$signed`.
    #[inline(never)]
    fn placement_against_the_model<const N: usize>() {
      for bits in widths::<N>() {
        for rounded in floats::rounded_samples(bits) {
          assert_eq!(
            place_magnitude::<N>(rounded, bits),
            floats::place(rounded, bits, $signed)
              .map(|p| bigint::limbs_of_pattern::<Limb, N>(&p, $signed)),
            "{rounded:?} at {bits} bits"
          );
        }
      }
    }

    /// The placement of rounded integers into no limbs to three, and under Miri into no limbs and
    /// one.
    #[test]
    fn placement_matches_the_model() {
      placement_against_the_model::<0>();
      placement_against_the_model::<1>();
      if !bigint::tier().is_miri() {
        placement_against_the_model::<2>();
        placement_against_the_model::<3>();
      }
    }
  };
}

pub(crate) use limb_layer_tests;

/// Defines, in the `tests` module of an instance of `limb_layer!` for a limb type other than `u64`,
/// after `limb_layer_tests!`, the helpers of the tests that compare the instance with native
/// integers and with the layer for `[u64; N]`: `other_limb_tests!(unsigned)` for a lower layer,
/// and `other_limb_tests!(signed)` for an upper layer. The samples depend on the limb type only
/// through `B`.
macro_rules! other_limb_tests {
  (unsigned) => {
    /// Values around zero, the limb boundaries, the powers of ten and the limit of `u128`.
    fn samples() -> Vec<u128> {
      let mut values = vec![0, 1, 2, 9, 10, u128::MAX, u128::MAX - 1];
      // `2^(B * k)` for each `k` from 1 below `128 / B`, and `2^127`.
      for boundary in (1..128 / B).map(|k| 1u128 << (B * k)).chain([1 << 127]) {
        values.extend([boundary - 1, boundary, boundary + 1]);
      }
      for exp in 1..=38 {
        let power = 10u128.pow(exp);
        values.extend([power - 1, power, power + 1]);
      }
      values
    }

    /// The samples that `T` holds, or under Miri every third of them, as `bigint::thin` keeps them.
    fn samples_of<T: TryFrom<u128> + bigint::Sample>() -> Vec<T> {
      bigint::thin(
        samples()
          .into_iter()
          .filter_map(|value| T::try_from(value).ok())
          .collect(),
      )
    }

    /// `value` in `N` limbs, least significant first. Requires `B * N <= 128` and
    /// `value < 2^(B * N)`.
    fn limbs_of<T: Into<u128>, const N: usize>(value: T) -> [Limb; N] {
      let value = value.into();
      core::array::from_fn(|i| (value >> (B as usize * i)) as Limb)
    }

    /// The integer in `value` in `N` limbs of 64 bits, least significant first: each run of
    /// `64 / B` limbs joined into one, or each limb of 128 bits split into two, the low half
    /// first. Requires `B * M == 64 * N`.
    const fn to_u64_limbs<const M: usize, const N: usize>(value: &[Limb; M]) -> [u64; N] {
      const { assert!(B as usize * M == 64 * N) };
      // Both arrays hold the integer in the same little-endian bytes.
      let mut bytes = [[0; 8]; N];
      let flat = bytes.as_flattened_mut();
      let mut i = 0;
      while i < M {
        let limb = value[i].to_le_bytes();
        let mut k = 0;
        while k < limb.len() {
          flat[limb.len() * i + k] = limb[k];
          k += 1;
        }
        i += 1;
      }
      let mut words = [0; N];
      let mut i = 0;
      while i < N {
        words[i] = u64::from_le_bytes(bytes[i]);
        i += 1;
      }
      words
    }

    /// Checks the layer for `[Limb; M]` against the layer for `[u64; N]`, which holds the same
    /// integers in limbs of 64 bits. It allocates nothing, so that it also runs on 32-bit Miri,
    /// where the tests against `num-bigint` run out of addresses.
    fn matches_the_u64_layer<const M: usize, const N: usize>() {
      use crate::int::unsigned::b64;

      const { assert!(B as usize * M == 64 * N) };
      let mut rng = Rng(0x5eed_3264 ^ N as u64);
      let count = if cfg!(miri) { 16 } else { 2000 };
      for _ in 0..count {
        // Nonzero values, whose limbs have every normalization shift of a limb.
        let (a, b) = (rng.limbs::<M>(), rng.limbs::<M>());
        let (wide_a, wide_b): ([u64; N], [u64; N]) = (to_u64_limbs(&a), to_u64_limbs(&b));
        assert_eq!(cmp(&a, &b), b64::cmp(&wide_a, &wide_b));
        assert_eq!(le(&a, &b), b64::le(&wide_a, &wide_b));
        let (sum, carry) = overflowing_add(&a, &b);
        assert_eq!(
          (to_u64_limbs(&sum), carry),
          b64::overflowing_add(&wide_a, &wide_b)
        );
        let (difference, borrow) = overflowing_sub(&a, &b);
        assert_eq!(
          (to_u64_limbs(&difference), borrow),
          b64::overflowing_sub(&wide_a, &wide_b)
        );
        let (quotient, remainder) = div_rem(&a, &b);
        assert_eq!(
          (to_u64_limbs(&quotient), to_u64_limbs(&remainder)),
          b64::div_rem(&wide_a, &wide_b),
          "{a:x?} / {b:x?}"
        );
        assert_eq!(to_u64_limbs(&gcd(&a, &b)), b64::gcd(&wide_a, &wide_b));
        assert_eq!(
          checked_lcm_bits(&a, &b, 64 * N as u32).map(|lcm| to_u64_limbs(&lcm)),
          b64::checked_lcm_bits(&wide_a, &wide_b, 64 * N as u32)
        );
        let (eg, ex, ey) = extended_gcd(&a, &b);
        assert_eq!(
          (to_u64_limbs(&eg), to_u64_limbs(&ex), to_u64_limbs(&ey)),
          b64::extended_gcd(&wide_a, &wide_b)
        );
        let full_bits = 64 * N as u32;
        let (mixed_sum, mixed_sum_ord) = add_signed_bits(&a, &b, full_bits);
        assert_eq!(
          (to_u64_limbs(&mixed_sum), mixed_sum_ord),
          b64::add_signed_bits(&wide_a, &wide_b, full_bits)
        );
        let (mixed_diff, mixed_diff_ord) = sub_signed_bits(&a, &b, full_bits);
        assert_eq!(
          (to_u64_limbs(&mixed_diff), mixed_diff_ord),
          b64::sub_signed_bits(&wide_a, &wide_b, full_bits)
        );
        assert_eq!(
          checked_signed_diff_bits(&a, &b, full_bits).map(|diff| to_u64_limbs(&diff)),
          b64::checked_signed_diff_bits(&wide_a, &wide_b, full_bits)
        );
        let source = (rng.next() as u128) << 64 | rng.next() as u128;
        let field_bits = (rng.next() % (full_bits.min(128) as u64 + 1)) as u32;
        let field_start = (rng.next() % (129 - field_bits as u64)) as u32;
        assert_eq!(
          to_u64_limbs(&extract_bits::<M>(source, field_start, field_bits)),
          b64::extract_bits::<N>(source, field_start, field_bits)
        );
        assert_eq!(
          inv_ring_bits(&a, full_bits).map(|inv| to_u64_limbs(&inv)),
          b64::inv_ring_bits(&wide_a, full_bits)
        );
        let mut odd_m = b;
        odd_m[0] |= 1;
        let wide_m: [u64; N] = to_u64_limbs(&odd_m);
        if let Some(m_inv) = b64::inv_ring_bits(&wide_m, full_bits) {
          let inv = m_inv[0].wrapping_neg();
          assert_eq!(
            mul_redc_bits(&a, &b, &odd_m, inv, full_bits).map(|p| to_u64_limbs(&p)),
            b64::mul_redc_bits(&wide_a, &wide_b, &wide_m, inv, full_bits)
          );
          assert_eq!(
            square_redc_bits(&a, &odd_m, inv, full_bits).map(|s| to_u64_limbs(&s)),
            b64::square_redc_bits(&wide_a, &wide_m, inv, full_bits)
          );
        }
        for mode in bigint::MODES {
          let (rounded, remainder, away) = round_div(&a, &b, mode);
          assert_eq!(
            (to_u64_limbs(&rounded), to_u64_limbs(&remainder), away),
            b64::round_div(&wide_a, &wide_b, mode)
          );
        }

        // The low `B * M / 2` bits, whose product is representable: the low half of the limbs,
        // or for an odd `M`, also the low half of the middle limb.
        let half = B as usize * M / 2;
        let low = |value: &[Limb; M]| -> [Limb; M] {
          core::array::from_fn(|i| match half.saturating_sub(B as usize * i) {
            0 => 0,
            kept if kept >= B as usize => value[i],
            kept => value[i] & (Limb::MAX >> (B as usize - kept)),
          })
        };
        let (low_a, low_b) = (low(&a), low(&b));
        let (wide_low_a, wide_low_b): ([u64; N], [u64; N]) =
          (to_u64_limbs(&low_a), to_u64_limbs(&low_b));
        assert_eq!(
          to_u64_limbs(&mul(&low_a, &low_b)),
          b64::mul(&wide_low_a, &wide_low_b)
        );

        let exp = (rng.next() % (20 * N as u64 + 2)) as u32;
        let product = checked_mul_pow10(&a, exp);
        assert_eq!(
          product.map(|product| to_u64_limbs(&product)),
          b64::checked_mul_pow10(&wide_a, exp)
        );
        if product.is_some() {
          assert_eq!(
            to_u64_limbs(&mul_pow10(&a, exp)),
            b64::mul_pow10(&wide_a, exp)
          );
        }
        let (quotient, remainder) = div_rem_pow10(&a, exp);
        assert_eq!(
          (to_u64_limbs(&quotient), to_u64_limbs(&remainder)),
          b64::div_rem_pow10(&wide_a, exp)
        );

        let bits = (rng.next() % (64 * N as u64 + 1)) as u32;
        assert_eq!(fits_bits(&a, bits), b64::fits_bits(&wide_a, bits));
        assert_eq!(
          to_u64_limbs(&max_of_bits::<M>(bits)),
          b64::max_of_bits::<N>(bits)
        );

        // The digits agree and read back. Both layers need `20 * N` bytes at most.
        let (mut buf, mut wide_buf) = ([0; 160], [0; 160]);
        let start = write_digits_into(&a, &mut buf);
        let wide_start = b64::write_digits_into(&wide_a, &mut wide_buf);
        assert_eq!(&buf[start..], &wide_buf[wide_start..]);
        assert_eq!(push_digits(&[0; M], &buf, start, buf.len()), a);
        // Both parsers read the digits back at the width of the limbs, and agree one bit below it,
        // where the top bit of `a` decides whether they overflow.
        let top = B * M as u32;
        assert_eq!(from_str_radix_bits::<M>(&buf[start..], 10, top), Ok(a));
        assert_eq!(
          from_str_radix_bits::<M>(&buf[start..], 10, top - 1).map(|value| to_u64_limbs(&value)),
          b64::from_str_radix_bits::<N>(&wide_buf[wide_start..], 10, top - 1),
          "{a:x?} at {} bits",
          top - 1
        );
      }
    }
  };
  (signed) => {
    /// Values around zero, the limb boundaries, the powers of ten and the limits of `i128`.
    fn samples() -> Vec<i128> {
      let mut values = vec![
        0,
        1,
        -1,
        9,
        -9,
        i128::MAX,
        i128::MIN,
        i128::MAX - 1,
        i128::MIN + 1,
      ];
      // `2^(B * k - 1)` and `2^(B * k)` for each `k` from 1 below `128 / B`.
      for shift in (1..128 / B).map(|k| B * k) {
        for boundary in [1i128 << (shift - 1), 1 << shift] {
          values.extend([boundary - 1, boundary, boundary + 1]);
          values.extend([1 - boundary, -boundary, -boundary - 1]);
        }
      }
      for exp in 1..=38 {
        let power = 10i128.pow(exp);
        values.extend([power - 1, power, power + 1, 1 - power, -power, -power - 1]);
      }
      values
    }

    /// The samples that `T` holds, or under Miri every third of them, as `bigint::thin` keeps them.
    fn samples_of<T: TryFrom<i128> + bigint::Sample>() -> Vec<T> {
      bigint::thin(
        samples()
          .into_iter()
          .filter_map(|value| T::try_from(value).ok())
          .collect(),
      )
    }

    /// `value` in `N` limbs of two's complement, least significant first. Requires `B * N <= 128`
    /// and `value` to be within the range of `B * N` bits.
    fn limbs_of<T: Into<i128>, const N: usize>(value: T) -> [Limb; N] {
      let value = value.into();
      core::array::from_fn(|i| (value >> (B as usize * i)) as Limb)
    }

    /// The unsigned integer `value` in `N` limbs, least significant first. Requires
    /// `B * N <= 128` and `value < 2^(B * N)`.
    fn unsigned_limbs_of<T: Into<u128>, const N: usize>(value: T) -> [Limb; N] {
      let value = value.into();
      core::array::from_fn(|i| (value >> (B as usize * i)) as Limb)
    }
  };
}

pub(crate) use other_limb_tests;

/// Defines a test that compares `N` limbs with the native integer of `B * N` bits:
/// `native_oracle!(unsigned name, native, N)` in the `tests` module of a lower layer, and
/// `native_oracle!(signed name, native, N)` in that of an upper layer, after
/// `other_limb_tests!`.
macro_rules! native_oracle {
  (unsigned $name:ident, $native:ident, $n:literal) => {
    #[test]
    fn $name() {
      let samples: Vec<$native> = samples_of();
      let max_exp = $native::MAX.ilog10();
      // At the full width, the arithmetic of a width is the native arithmetic.
      let bits = $native::BITS;
      for &a in &samples {
        let limbs_a: [Limb; $n] = limbs_of(a);
        assert_eq!(is_zero(&limbs_a), a == 0);
        assert_eq!(is_positive(&limbs_a), a > 0);
        assert_eq!(is_one(&limbs_a), a == 1);
        let (negated, borrow) = a.overflowing_neg();
        assert_eq!(
          overflowing_neg_bits(&limbs_a, bits),
          (limbs_of(negated), borrow)
        );
        for &b in &samples {
          let limbs_b: [Limb; $n] = limbs_of(b);
          assert_eq!(cmp(&limbs_a, &limbs_b), a.cmp(&b));
          assert_eq!(le(&limbs_a, &limbs_b), a <= b);
          let (sum, carry) = a.overflowing_add(b);
          assert_eq!(overflowing_add(&limbs_a, &limbs_b), (limbs_of(sum), carry));
          assert_eq!(
            overflowing_add_bits(&limbs_a, &limbs_b, bits),
            (limbs_of(sum), carry)
          );
          let (difference, borrow) = a.overflowing_sub(b);
          assert_eq!(
            overflowing_sub(&limbs_a, &limbs_b),
            (limbs_of(difference), borrow)
          );
          assert_eq!(
            overflowing_sub_bits(&limbs_a, &limbs_b, bits),
            (limbs_of(difference), borrow)
          );
          let (product, overflow) = a.overflowing_mul(b);
          assert_eq!(
            overflowing_mul(&limbs_a, &limbs_b),
            (limbs_of(product), overflow)
          );
          assert_eq!(
            overflowing_mul_bits(&limbs_a, &limbs_b, bits),
            (limbs_of(product), overflow)
          );
          assert_eq!(
            checked_add(&limbs_a, &limbs_b),
            a.checked_add(b).map(limbs_of)
          );
          assert_eq!(
            checked_sub(&limbs_a, &limbs_b),
            a.checked_sub(b).map(limbs_of)
          );
          if let Some(product) = a.checked_mul(b) {
            assert_eq!(mul(&limbs_a, &limbs_b), limbs_of(product));
          }
          if b != 0 {
            assert_eq!(
              div_rem(&limbs_a, &limbs_b),
              (limbs_of(a / b), limbs_of(a % b)),
              "{a} / {b}"
            );
          }
        }
        // Up to two exponents beyond the largest power of ten that the type holds.
        for exp in 0..=max_exp + 2 {
          let power = $native::checked_pow(10, exp);
          // Zero times any power is zero; otherwise the power itself must fit.
          let product = match a {
            0 => Some(0),
            _ => power.and_then(|power| a.checked_mul(power)),
          };
          assert_eq!(checked_mul_pow10(&limbs_a, exp), product.map(limbs_of));
          if let Some(product) = product {
            assert_eq!(mul_pow10(&limbs_a, exp), limbs_of(product));
          }
          let (quotient, remainder) = div_rem_pow10(&limbs_a, exp);
          match power {
            Some(power) => assert_eq!(
              (quotient, remainder),
              (limbs_of(a / power), limbs_of(a % power))
            ),
            None => assert_eq!((quotient, remainder), ([0; $n], limbs_a)),
          }
        }

        // The buffer of the digits of the native type.
        let mut buf = vec![0xff; $native::MAX.to_string().len()];
        let start = write_digits_into(&limbs_a, &mut buf);
        assert_eq!(&buf[start..], a.to_string().as_bytes());
      }
      for exp in 0..=max_exp {
        assert_eq!(pow10::<$n>(exp), limbs_of($native::pow(10, exp)));
        assert_eq!(
          max_magnitude::<$n>(exp),
          limbs_of($native::pow(10, exp) - 1)
        );
      }
    }
  };
  (signed $name:ident, $native:ident, $n:literal) => {
    #[test]
    fn $name() {
      let samples: Vec<$native> = samples_of();
      let max_exp = $native::MAX.ilog10();
      // At the full width, the arithmetic of a width is the native arithmetic.
      let bits = $native::BITS;
      for &a in &samples {
        let limbs_a: [Limb; $n] = limbs_of(a);
        assert_eq!(is_negative(&limbs_a), a < 0);
        assert_eq!(is_positive(&limbs_a), a > 0);
        assert_eq!(is_zero(&limbs_a), a == 0);
        assert_eq!(unsigned_abs(&limbs_a), unsigned_limbs_of(a.unsigned_abs()));
        if a != $native::MIN {
          assert_eq!(neg(&limbs_a), limbs_of(-a));
          assert_eq!(abs(&limbs_a), limbs_of(a.abs()));
        }
        assert_eq!(is_one(&limbs_a), a == 1);
        assert_eq!(signum(&limbs_a), limbs_of(a.signum()));
        let (negated, overflow) = a.overflowing_neg();
        assert_eq!(
          overflowing_neg_bits(&limbs_a, bits),
          (limbs_of(negated), overflow)
        );
        for &b in &samples {
          let limbs_b: [Limb; $n] = limbs_of(b);
          assert_eq!(cmp(&limbs_a, &limbs_b), a.cmp(&b));
          assert_eq!(le(&limbs_a, &limbs_b), a <= b);
          let (sum, overflow) = a.overflowing_add(b);
          assert_eq!(
            overflowing_add_bits(&limbs_a, &limbs_b, bits),
            (limbs_of(sum), overflow)
          );
          let (difference, overflow) = a.overflowing_sub(b);
          assert_eq!(
            overflowing_sub_bits(&limbs_a, &limbs_b, bits),
            (limbs_of(difference), overflow)
          );
          let (product, overflow) = a.overflowing_mul(b);
          assert_eq!(
            overflowing_mul_bits(&limbs_a, &limbs_b, bits),
            (limbs_of(product), overflow)
          );
          assert_eq!(
            checked_add(&limbs_a, &limbs_b),
            a.checked_add(b).map(limbs_of)
          );
          assert_eq!(
            checked_sub(&limbs_a, &limbs_b),
            a.checked_sub(b).map(limbs_of)
          );
          if let Some(product) = a.checked_mul(b) {
            assert_eq!(mul(&limbs_a, &limbs_b), limbs_of(product));
          }
          // As for `/` and `%`, a zero divisor and `MIN / -1` are excluded.
          if b != 0 && (a, b) != ($native::MIN, -1) {
            assert_eq!(
              div_rem(&limbs_a, &limbs_b),
              (limbs_of(a / b), limbs_of(a % b)),
              "{a} / {b}"
            );
          }
        }
        for exp in 0..=max_exp {
          let power = $native::pow(10, exp);
          assert_eq!(
            checked_mul_pow10(&limbs_a, exp),
            a.checked_mul(power).map(limbs_of)
          );
          if let Some(product) = a.checked_mul(power) {
            assert_eq!(mul_pow10(&limbs_a, exp), limbs_of(product));
          }
          // As with `/` and `%`, the quotient and the remainder have the sign of `a`.
          assert_eq!(
            div_rem_pow10(&limbs_a, exp),
            (limbs_of(a / power), limbs_of(a % power))
          );
        }

        // The buffer of the digits of the native type: `MAX` has as many as `|MIN|`.
        let mut buf = vec![0xff; $native::MAX.to_string().len()];
        let start = write_digits_into(&limbs_a, &mut buf);
        assert_eq!(&buf[start..], a.unsigned_abs().to_string().as_bytes());
        if a >= 0 {
          let digits = a.to_string();
          assert_eq!(
            push_digits(&[0; $n], digits.as_bytes(), 0, digits.len()),
            limbs_a
          );
        }
      }
    }
  };
}

pub(crate) use native_oracle;
