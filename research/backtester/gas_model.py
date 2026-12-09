"""Base OP Stack (Ecotone / Fjord) L1 Data Fee + L2 Execution Fee gas cost model."""

from __future__ import annotations

from dataclasses import dataclass

# OP Stack Fjord linear regression constants for FastLZ compressed tx size estimation
# Matches Optimism GasPriceOracle (Fjord) specification:
#   estimatedSize = max(minTransactionSize, intercept + fastlzCoef * fastlzSize) / 1e6
FJORD_INTERCEPT = -42_585_600
FJORD_FASTLZ_COEF = 836_500
FJORD_MIN_TX_SIZE = 100_000_000  # 100 bytes scaled by 1e6
SCALAR_PRECISION = 1_000_000
FJORD_L1_FEE_DIVISOR = 1_000_000_000_000  # 1e12 (1e6 * 1e6)


@dataclass(frozen=True)
class BaseGasParams:
    """Per-block OP Stack gas parameters on Base Mainnet."""

    l2_base_fee_wei: int = 5_000_000  # 0.005 gwei typical Base L2 base fee
    l2_priority_fee_wei: int = 10_000_000  # 0.01 gwei competitive priority fee
    l1_base_fee_wei: int = 15_000_000_000  # 15 gwei Ethereum L1 base fee
    l1_blob_base_fee_wei: int = 1_000_000_000  # 1 gwei Ethereum L1 blob base fee
    base_fee_scalar: int = 1_368  # Base Mainnet Fjord scalar
    blob_base_fee_scalar: int = 810_949  # Base Mainnet Fjord blob scalar


@dataclass(frozen=True)
class GasCostBreakdown:
    """Full atomic transaction gas breakdown on Base."""

    l2_gas_used: int
    l2_execution_fee_wei: int
    l1_data_fee_wei: int

    @property
    def total_fee_wei(self) -> int:
        return self.l2_execution_fee_wei + self.l1_data_fee_wei


def estimate_l1_data_fee_fjord(
    fastlz_size_bytes: int,
    params: BaseGasParams,
) -> int:
    """Calculate OP Stack Fjord L1 Data Fee matching GasPriceOracle.getL1Fee."""
    if fastlz_size_bytes <= 0:
        return 0
    estimated_size_scaled = max(
        FJORD_MIN_TX_SIZE,
        FJORD_INTERCEPT + FJORD_FASTLZ_COEF * fastlz_size_bytes,
    )
    weighted_l1_gas_price = (
        16 * params.base_fee_scalar * params.l1_base_fee_wei
        + params.blob_base_fee_scalar * params.l1_blob_base_fee_wei
    )
    return (estimated_size_scaled * weighted_l1_gas_price) // FJORD_L1_FEE_DIVISOR


def compute_base_tx_cost(
    l2_gas_used: int,
    params: BaseGasParams,
    fastlz_size_bytes: int = 240,
) -> GasCostBreakdown:
    """Compute total Base L2 + L1 transaction cost in wei.

    A packed Yul 2-hop atomic arbitrage calldata payload on Base is typically ~200-280
    FastLZ-compressed bytes and consumes ~180,000-260,000 L2 gas.
    """
    l2_exec_fee = l2_gas_used * (params.l2_base_fee_wei + params.l2_priority_fee_wei)
    l1_data_fee = estimate_l1_data_fee_fjord(fastlz_size_bytes, params)
    return GasCostBreakdown(
        l2_gas_used=l2_gas_used,
        l2_execution_fee_wei=l2_exec_fee,
        l1_data_fee_wei=l1_data_fee,
    )
