use numo::{ExtendedGcd, Uint, typenum::U1};

fn coefficients<T: ExtendedGcd>(a: T, b: T) {
  let _ = a.extended_gcd(&b);
}

fn main() {
  // One signed bit holds only -1 and 0, so `Uint<U1>` holds no coefficient one.
  coefficients(Uint::<U1>::ONE, Uint::<U1>::ONE);
}
