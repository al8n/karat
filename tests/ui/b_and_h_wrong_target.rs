use numo::{B32, H32, b, h};

// `b!` only constructs `FixedBytes`, and `h!` only constructs `FixedHash`.
const _: H32 = b!("0x12345678" as H32);
const _: B32 = h!("0x12345678" as B32);

fn main() {}
