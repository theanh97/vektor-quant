# %% [markdown]
# # Vektor Phase 1 — AMM Curve, Optimal Trade Sizing & Base OP Stack Gas Analysis
#
# Interactive percent-format notebook (compatible with VS Code Jupyter & Jupytext)
# exploring price impact across Uniswap v3 and Aerodrome v2, and verifying Base
# Fjord L1 Data Fee + L2 Execution Fee break-even thresholds.

# %%
from pathlib import Path

from backtester.amm_math import (
    AerodromeV2PoolState,
    ConcentratedPoolState,
    price_to_sqrt_price_x96,
)
from backtester.engine import generate_synthetic_base_snapshots, run_backtest
from backtester.gas_model import BaseGasParams, compute_base_tx_cost
from backtester.optimizer import find_optimal_two_pool_arb
from extractors.constants import (
    AERODROME_V2_WETH_USDC_VOLATILE_BASE,
    UNISWAP_V3_WETH_USDC_500_BASE,
)

# %% [markdown]
# ## 1. Base OP Stack L1 + L2 Gas Cost Sensitivity

# %%
for l1_gwei in (5, 15, 40, 100):
    params = BaseGasParams(l1_base_fee_wei=l1_gwei * 10**9)
    cost = compute_base_tx_cost(l2_gas_used=220_000, params=params, fastlz_size_bytes=240)
    print(
        f"L1={l1_gwei:>3} gwei | L2={cost.l2_execution_fee_wei / 1e18:.8f} ETH | "
        f"L1={cost.l1_data_fee_wei / 1e18:.8f} ETH | Total={cost.total_fee_wei / 1e18:.8f} ETH"
    )

# %% [markdown]
# ## 2. Single-Block Optimal Trade Sizing (50 bps Dislocation)

# %%
pool_univ3 = ConcentratedPoolState(
    address=UNISWAP_V3_WETH_USDC_500_BASE,
    protocol="uniswap_v3",
    sqrt_price_x96=price_to_sqrt_price_x96(3_000.0),
    liquidity=85_000_000_000_000_000,
    fee_pips=500,
)
pool_aero = AerodromeV2PoolState(
    address=AERODROME_V2_WETH_USDC_VOLATILE_BASE,
    reserve0=1_400 * 10**18,
    reserve1=int(1_400 * 3_015.0 * 10**6),  # +50 bps higher on Aerodrome
    fee_bps=30,
    is_stable=False,
)

opp = find_optimal_two_pool_arb(pool_univ3, pool_aero, BaseGasParams())
print("Optimal Opportunity:", opp)

# %% [markdown]
# ## 3. Multi-Block Polars + DuckDB Backtest

# %%
sample_dir = Path("data/notebook_sample")
generate_synthetic_base_snapshots(sample_dir, num_blocks=2_000, seed=7)
summary, trades = run_backtest(sample_dir)
print(summary)
print(trades.head(5))
