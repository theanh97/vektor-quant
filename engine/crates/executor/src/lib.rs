//! Transaction calldata builder, local Nonce Manager, and EIP-1559 Tx Lifecycle Manager.

use alloy_primitives::{Bytes, U256};
use alloy_sol_types::SolCall;
use std::sync::atomic::{AtomicU64, Ordering};
use tracing::info;
use vektor_common::{abi::VektorExecutor, encode_packed_route, ArbCandidate, BaseGasParams};

/// Lock-free local Nonce Manager with automatic resync support on RPC nonce mismatch.
pub struct NonceManager {
    next_nonce: AtomicU64,
}

impl NonceManager {
    pub fn new(initial_nonce: u64) -> Self {
        Self {
            next_nonce: AtomicU64::new(initial_nonce),
        }
    }

    pub fn allocate(&self) -> u64 {
        self.next_nonce.fetch_add(1, Ordering::AcqRel)
    }

    pub fn resync(&self, chain_nonce: u64) {
        self.next_nonce.store(chain_nonce, Ordering::Release);
    }

    pub fn peek(&self) -> u64 {
        self.next_nonce.load(Ordering::Acquire)
    }
}

/// EIP-1559 fee envelope supporting replacement speed-up bumps (minimum +15% per bump).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Eip1559Fees {
    pub max_fee_per_gas: u128,
    pub max_priority_fee_per_gas: u128,
}

impl Eip1559Fees {
    pub fn from_base_params(params: &BaseGasParams) -> Self {
        let priority = params.l2_priority_fee_wei;
        // 2x L2 base fee headroom + priority fee
        let max_fee = params.l2_base_fee_wei.saturating_mul(2).saturating_add(priority);
        Self {
            max_fee_per_gas: max_fee,
            max_priority_fee_per_gas: priority,
        }
    }

    /// Compute replacement fee bump for stuck transaction speed-up or cancellation.
    pub fn bump_for_replacement(self, bump_bps: u128, max_priority_cap: u128) -> Self {
        let factor = 10_000 + bump_bps.max(1_500);
        let new_priority = (self.max_priority_fee_per_gas * factor / 10_000).min(max_priority_cap);
        let new_max_fee = (self.max_fee_per_gas * factor / 10_000).max(new_priority);
        Self {
            max_fee_per_gas: new_max_fee,
            max_priority_fee_per_gas: new_priority,
        }
    }
}

/// Build ABI-encoded calldata for `VektorExecutor.executeFlashArb(...)`.
pub fn build_flash_arb_calldata(candidate: &ArbCandidate, min_profit_wei: U256) -> Bytes {
    let packed_steps = encode_packed_route(&candidate.opposing_steps);
    let call = VektorExecutor::executeFlashArbCall {
        flashPool: candidate.flash_pool,
        flashDexType: candidate.flash_dex.as_u8(),
        flashTokenIn: candidate.flash_token_in,
        zeroForOne: candidate.flash_zero_for_one,
        amountIn: candidate.amount_in,
        minProfit: min_profit_wei,
        packedSteps: packed_steps,
    };
    Bytes::from(call.abi_encode())
}

/// Prepared signed-ready transaction payload for Shadow Mode logging or Live RPC submission.
#[derive(Debug, Clone)]
pub struct PreparedTx {
    pub nonce: u64,
    pub fees: Eip1559Fees,
    pub calldata: Bytes,
    pub shadow_mode: bool,
}

pub fn prepare_execution(
    nonce_manager: &NonceManager,
    candidate: &ArbCandidate,
    gas_params: &BaseGasParams,
    min_profit_wei: U256,
    shadow_mode: bool,
) -> PreparedTx {
    let nonce = if shadow_mode {
        nonce_manager.peek()
    } else {
        nonce_manager.allocate()
    };
    let fees = Eip1559Fees::from_base_params(gas_params);
    let calldata = build_flash_arb_calldata(candidate, min_profit_wei);

    info!(
        block = candidate.block_number,
        nonce,
        shadow_mode,
        calldata_bytes = calldata.len(),
        "Prepared VektorExecutor atomic arbitrage transaction"
    );

    PreparedTx {
        nonce,
        fees,
        calldata,
        shadow_mode,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonce_manager_allocates_and_resyncs() {
        let nm = NonceManager::new(10);
        assert_eq!(nm.allocate(), 10);
        assert_eq!(nm.allocate(), 11);
        nm.resync(15);
        assert_eq!(nm.allocate(), 15);
    }

    #[test]
    fn replacement_fee_respects_minimum_bump_and_cap() {
        let fees = Eip1559Fees::from_base_params(&BaseGasParams::default());
        let bumped = fees.bump_for_replacement(2_000, 11_000_000);
        assert_eq!(bumped.max_priority_fee_per_gas, 11_000_000);
        assert!(bumped.max_fee_per_gas > fees.max_fee_per_gas);
    }
}
