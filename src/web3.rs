//! Curated Web3 domain type aliases and compile-time literal macros.
//!
//! This module is unconditional and requires zero extra dependencies, collecting idiomatic
//! Ethereum/EVM, Solana/Ed25519, and Bitcoin/secp256k1 aliases alongside [`b!`], [`h!`], [`n!`],
//! and [`dec!`].
//!
//! ```
//! use numo::web3::{Address, Selector, TxHash, U256, b, h, n};
//!
//! const VITALIK: Address = h!("0xd8dA6BF26964aF9D7eEd9e03E53415D37aA96045");
//! const TRANSFER: Selector = b!("0xa905_9cbb");
//! const ONE_ETH_WEI: U256 = n!(1_000_000_000_000_000_000);
//!
//! assert_eq!(size_of::<Address>(), 20);
//! assert_eq!(align_of::<Address>(), 1);
//! assert_eq!(size_of::<TxHash>(), 32);
//! assert_eq!(TRANSFER.to_be_bytes(), [0xa9, 0x05, 0x9c, 0xbb]);
//! assert_eq!(VITALIK.abbr().to_string(), "0xd8da6bf2..7aa96045");
//! assert_eq!(ONE_ETH_WEI.to_string(), "1000000000000000000");
//! ```

/// 20-byte (160-bit) Ethereum / EVM account or contract address.
///
/// Default storage: `[u8; 20]` (`size = 20`, `align = 1`, zero padding, zero-copy `&[u8; 20]`).
pub type Address = crate::H160;

/// 32-byte (256-bit) transaction hash or digest.
///
/// Default storage: `[u64; 4]` (`size = 32`, 64-bit word comparisons and XOR).
pub type TxHash = crate::H256;

/// 32-byte (256-bit) block header hash.
///
/// Default storage: `[u64; 4]`.
pub type BlockHash = crate::H256;

/// 32-byte (256-bit) EVM storage slot key.
///
/// Default storage: `[u64; 4]`.
pub type StorageKey = crate::H256;

/// 4-byte (32-bit) EVM ABI function or custom-error selector.
///
/// Default storage: `u32` (single 32-bit register).
pub type Selector = crate::B32;

/// 8-byte (64-bit) Ethereum block header nonce.
///
/// Default storage: `u64` (single 64-bit register).
pub type BlockNonce = crate::B64;

/// 256-byte (2048-bit) Ethereum log Bloom filter.
///
/// Default storage: `[u64; 32]` (for a pointer-sized stack footprint, use `BoxedBloom`).
pub type Bloom = crate::B2048;

/// Heap-allocated 256-byte Ethereum log Bloom filter
/// (`size_of::<BoxedBloom>() == size_of::<usize>()`).
#[cfg(any(feature = "std", feature = "alloc"))]
#[cfg_attr(docsrs, doc(cfg(any(feature = "std", feature = "alloc"))))]
pub type BoxedBloom = crate::FixedBytes<crate::typenum::U2048, std::boxed::Box<[u64; 32]>>;

/// 33-byte (264-bit) SEC1 compressed secp256k1 or P-256 public key (`0x02`/`0x03` || 32-byte `X`).
///
/// Default storage: `[u8; 33]` (`size = 33`, `align = 1`, zero padding).
pub type CompressedPubkey = crate::H264;

/// 65-byte (520-bit) Ethereum recoverable ECDSA signature (`r` (32 B) || `s` (32 B) || `v` (1 B)).
///
/// Default storage: `[u8; 65]` (`size = 65`, `align = 1`, zero padding).
pub type EthSignature = crate::H520;

/// 32-byte (256-bit) Ed25519 or Solana public key or account address.
///
/// Default storage: `[u64; 4]`.
pub type Pubkey = crate::H256;

/// 64-byte (512-bit) Ed25519 or Solana signature.
///
/// Default storage: `[u64; 8]`.
pub type Signature = crate::H512;

/// 256-bit unsigned EVM word (`Uint<U256, [u64; 4]>`), uppercase Web3 convention.
pub type U256 = crate::u256;

/// 256-bit two's-complement signed EVM word (`Int<U256, [u64; 4]>`), uppercase Web3 convention.
pub type I256 = crate::i256;

pub use crate::{
  B32, B64, B128, B160, B256, B512, B2048, FixedBytes, FixedBytesArray, FixedBytesN, FixedHash,
  H32, H64, H128, H160, H256, H264, H512, H520, HashBytes, HashBytesArray, b, dec, h, n,
};
