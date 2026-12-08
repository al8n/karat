use numo::n;

// `n!` is implemented for numo's inline integers and the ten native integers, not for floats or
// booleans.
const _: f64 = n!(5 as f64);

fn main() {
  let _flag: bool = n!(1);
}
