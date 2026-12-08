use numo::{NonZeroUint, Uint, n, typenum::U256};

type Boxed = Uint<U256, Box<[u64; 4]>>;
type BoxedNonZero = NonZeroUint<U256, Box<[u64; 4]>>;

fn main() {
  // A literal is a constant, which a heap storage cannot be: `n!(5 as u256).widen()` converts an
  // inline literal into a heap integer.
  let _value: Boxed = n!(5);
  let _nonzero: BoxedNonZero = n!(5);
}
