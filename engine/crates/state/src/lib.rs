//! Lock-free in-memory pool state store (`DashMap`) for sub-millisecond Hot Path reads.

use alloy_primitives::{Address, U256};
use dashmap::DashMap;
use serde::{Deserialize, Serialize};
use vektor_common::DexType;

/// Concentrated liquidity pool state (Uniswap v3 & Aerodrome Slipstream CL).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ConcentratedPool {
    pub address: Address,
    pub dex_type: DexType,
    pub token0: Address,
    pub token1: Address,
    pub sqrt_price_x96: U256,
    pub liquidity: u128,
    pub fee_pips: u32,
}

/// Aerodrome v2 Classic pool state (Volatile `xy=k` or Stable `x^3y+xy^3=k`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct AerodromeV2Pool {
    pub address: Address,
    pub token0: Address,
    pub token1: Address,
    pub reserve0: U256,
    pub reserve1: U256,
    pub fee_bps: u32,
    pub is_stable: bool,
}

/// Unified pool state enum stored in `StateManager`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum PoolState {
    Concentrated(ConcentratedPool),
    AerodromeV2(AerodromeV2Pool),
}

impl PoolState {
    pub fn address(&self) -> Address {
        match self {
            Self::Concentrated(p) => p.address,
            Self::AerodromeV2(p) => p.address,
        }
    }

    pub fn dex_type(&self) -> DexType {
        match self {
            Self::Concentrated(p) => p.dex_type,
            Self::AerodromeV2(_) => DexType::AerodromeV2,
        }
    }

    pub fn tokens(&self) -> (Address, Address) {
        match self {
            Self::Concentrated(p) => (p.token0, p.token1),
            Self::AerodromeV2(p) => (p.token0, p.token1),
        }
    }
}

/// Concurrent lock-free pool state manager.
#[derive(Default)]
pub struct StateManager {
    pools: DashMap<Address, PoolState>,
    last_block: std::sync::atomic::AtomicU64,
}

impl StateManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn upsert_pool(&self, state: PoolState) {
        self.pools.insert(state.address(), state);
    }

    pub fn get_pool(&self, address: &Address) -> Option<PoolState> {
        self.pools.get(address).map(|entry| *entry.value())
    }

    pub fn pools_for_pair(&self, token0: Address, token1: Address) -> Vec<PoolState> {
        self.pools
            .iter()
            .filter_map(|entry| {
                let (t0, t1) = entry.value().tokens();
                if t0 == token0 && t1 == token1 {
                    Some(*entry.value())
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn set_last_block(&self, block: u64) {
        self.last_block
            .store(block, std::sync::atomic::Ordering::Release);
    }

    pub fn last_block(&self) -> u64 {
        self.last_block.load(std::sync::atomic::Ordering::Acquire)
    }
}
