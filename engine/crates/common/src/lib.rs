//! Shared domain types, packed route encoder, Base OP Stack gas config, and Alloy ABI bindings.

use alloy_primitives::{Address, Bytes, B256, U256};
use alloy_sol_types::sol;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Single Source of Truth ABI bindings generated directly from Foundry build artifacts.
pub mod abi {
    use super::*;

    sol!(
        #[allow(missing_docs)]
        VektorExecutor,
        "../../../contracts/out/VektorExecutor.sol/VektorExecutor.json"
    );

    sol!(
        #[allow(missing_docs)]
        VektorVault,
        "../../../contracts/out/VektorVault.sol/VektorVault.json"
    );
}

/// Canonical Base Mainnet (Chain ID 8453) constants.
pub mod base {
    use alloy_primitives::{address, Address};

    pub const CHAIN_ID: u64 = 8453;
    pub const WETH: Address = address!("4200000000000000000000000000000000000006");
    pub const USDC: Address = address!("833589fCD6eDb6E08f4c7C32D4f71b54bdA02913");
    pub const OP_GAS_PRICE_ORACLE: Address = address!("420000000000000000000000000000000000000F");
    pub const UNIV3_WETH_USDC_500: Address = address!("d0b53D9277642d899DF5C87A3966A349A798F224");
    pub const AERO_CL_WETH_USDC: Address = address!("b2cc224c1c9feE385f8ad6a55b4d94E92359DC59");
    pub const AERO_V2_WETH_USDC: Address = address!("cDAC0d6c6C59727a65F87123615835054f8D7c56");
}

/// DEX protocol identifier matching `PackedRouteLib.sol`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum DexType {
    UniswapV3 = 0,
    AerodromeCL = 1,
    AerodromeV2 = 2,
}

impl DexType {
    pub const fn as_u8(self) -> u8 {
        self as u8
    }
}

/// Single hop in a multi-hop atomic arbitrage route.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwapStep {
    pub dex_type: DexType,
    pub pool: Address,
    pub token_in: Address,
    pub token_out: Address,
    pub zero_for_one: bool,
}

/// Packed step size in bytes (1 + 20 + 20 + 20 + 1 = 62), matching `PackedRouteLib.STEP_SIZE`.
pub const PACKED_STEP_SIZE: usize = 62;

/// Encode swap steps into the 62-byte-per-hop packed calldata format decoded by Yul in `PackedRouteLib`.
pub fn encode_packed_route(steps: &[SwapStep]) -> Bytes {
    let mut buf = Vec::with_capacity(steps.len() * PACKED_STEP_SIZE);
    for step in steps {
        buf.push(step.dex_type.as_u8());
        buf.extend_from_slice(step.pool.as_slice());
        buf.extend_from_slice(step.token_in.as_slice());
        buf.extend_from_slice(step.token_out.as_slice());
        buf.push(u8::from(step.zero_for_one));
    }
    Bytes::from(buf)
}

/// OP Stack Fjord gas parameters for Base Mainnet.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct BaseGasParams {
    pub l2_base_fee_wei: u128,
    pub l2_priority_fee_wei: u128,
    pub l1_base_fee_wei: u128,
    pub l1_blob_base_fee_wei: u128,
    pub base_fee_scalar: u128,
    pub blob_base_fee_scalar: u128,
}

impl Default for BaseGasParams {
    fn default() -> Self {
        Self {
            l2_base_fee_wei: 5_000_000,         // 0.005 gwei
            l2_priority_fee_wei: 10_000_000,    // 0.01 gwei
            l1_base_fee_wei: 15_000_000_000,    // 15 gwei
            l1_blob_base_fee_wei: 1_000_000_000, // 1 gwei
            base_fee_scalar: 1_368,
            blob_base_fee_scalar: 810_949,
        }
    }
}

/// Exact OP Stack Fjord L1 Data Fee calculation matching `GasPriceOracle.getL1Fee`.
pub fn estimate_l1_data_fee_fjord(fastlz_size_bytes: u64, params: &BaseGasParams) -> u128 {
    if fastlz_size_bytes == 0 {
        return 0;
    }
    const FJORD_INTERCEPT: i128 = -42_585_600;
    const FJORD_FASTLZ_COEF: i128 = 836_500;
    const FJORD_MIN_TX_SIZE: i128 = 100_000_000;
    const FJORD_DIVISOR: u128 = 1_000_000_000_000;

    let est_size = (FJORD_INTERCEPT + FJORD_FASTLZ_COEF * (fastlz_size_bytes as i128))
        .max(FJORD_MIN_TX_SIZE) as u128;
    let weighted_l1_gas_price = 16 * params.base_fee_scalar * params.l1_base_fee_wei
        + params.blob_base_fee_scalar * params.l1_blob_base_fee_wei;
    (est_size * weighted_l1_gas_price) / FJORD_DIVISOR
}

/// Hot-reloadable runtime configuration (swapped atomically via `ArcSwap` by the Control Plane).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeConfig {
    pub shadow_mode: bool,
    pub kill_switch: bool,
    pub min_profit_wei: U256,
    pub max_priority_fee_wei: u128,
    pub max_consecutive_reverts: u32,
    pub max_hourly_loss_usd: f64,
    pub max_node_lag_ms: u64,
    pub max_sim_drift_bps: u32,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            shadow_mode: true,
            kill_switch: false,
            min_profit_wei: U256::from(500_000_000_000_000u64), // 0.0005 ETH
            max_priority_fee_wei: 50_000_000,                   // 0.05 gwei
            max_consecutive_reverts: 3,
            max_hourly_loss_usd: 50.0,
            max_node_lag_ms: 500,
            max_sim_drift_bps: 250,
        }
    }
}

/// Candidate arbitrage opportunity discovered by `vektor-strategy`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArbCandidate {
    pub block_number: u64,
    pub flash_pool: Address,
    pub flash_dex: DexType,
    pub flash_token_in: Address,
    pub flash_zero_for_one: bool,
    pub amount_in: U256,
    pub opposing_steps: Vec<SwapStep>,
    pub expected_gross_profit_wei: U256,
    pub estimated_l2_fee_wei: u128,
    pub estimated_l1_fee_wei: u128,
    pub expected_net_profit_wei: U256,
}

/// Post-trade record emitted asynchronously to `vektor-accounting` (PostgreSQL + QuestDB).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountingEvent {
    pub block_number: u64,
    pub tx_hash: Option<B256>,
    pub shadow_mode: bool,
    pub flash_pool: Address,
    pub amount_in_wei: U256,
    pub sim_net_profit_wei: U256,
    pub actual_net_profit_wei: Option<i128>,
    pub sim_duration_us: u64,
    pub l2_gas_used: u64,
    pub l1_data_fee_wei: u128,
    pub reverted: bool,
}

#[derive(Debug, Error)]
pub enum VektorError {
    #[error("invalid route: {0}")]
    InvalidRoute(String),
    #[error("simulation failed: {0}")]
    SimulationFailed(String),
    #[error("risk check rejected execution: {0}")]
    RiskRejected(String),
    #[error("execution error: {0}")]
    ExecutionFailed(String),
    #[error("rpc / transport error: {0}")]
    Transport(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_route_matches_solidity_62_byte_layout() {
        let step = SwapStep {
            dex_type: DexType::UniswapV3,
            pool: base::UNIV3_WETH_USDC_500,
            token_in: base::USDC,
            token_out: base::WETH,
            zero_for_one: false,
        };
        let encoded = encode_packed_route(&[step]);
        assert_eq!(encoded.len(), PACKED_STEP_SIZE);
        assert_eq!(encoded[0], 0);
        assert_eq!(&encoded[1..21], base::UNIV3_WETH_USDC_500.as_slice());
        assert_eq!(&encoded[21..41], base::USDC.as_slice());
        assert_eq!(&encoded[41..61], base::WETH.as_slice());
        assert_eq!(encoded[61], 0);
    }

    #[test]
    fn alloy_abi_binding_encodes_execute_flash_arb() {
        use alloy_sol_types::SolCall;

        let call = abi::VektorExecutor::executeFlashArbCall {
            flashPool: base::AERO_CL_WETH_USDC,
            flashDexType: DexType::AerodromeCL.as_u8(),
            flashTokenIn: base::WETH,
            zeroForOne: true,
            amountIn: U256::from(1_000_000_000_000_000_000u128),
            minProfit: U256::from(1_000_000_000_000_000u128),
            packedSteps: Bytes::new(),
        };
        let calldata = call.abi_encode();
        assert!(calldata.len() > 4);
    }
}
