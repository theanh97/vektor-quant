"""Unit tests for Base OP Stack Fjord gas model and optimal trade sizing solver."""

from __future__ import annotations

from backtester.amm_math import (
    AerodromeV2PoolState,
    ConcentratedPoolState,
    price_to_sqrt_price_x96,
)
from backtester.gas_model import BaseGasParams, compute_base_tx_cost, estimate_l1_data_fee_fjord
from backtester.optimizer import find_optimal_two_pool_arb


def test_fjord_l1_data_fee_scales_with_l1_base_fee() -> None:
    low = BaseGasParams(l1_base_fee_wei=5_000_000_000)
    high = BaseGasParams(l1_base_fee_wei=50_000_000_000)
    fee_low = estimate_l1_data_fee_fjord(240, low)
    fee_high = estimate_l1_data_fee_fjord(240, high)
    assert fee_low > 0
    assert fee_high > fee_low * 2

    # With zero blob fee, L1 data fee scales linearly (10x) with L1 base fee
    low_no_blob = BaseGasParams(l1_base_fee_wei=5_000_000_000, l1_blob_base_fee_wei=0)
    high_no_blob = BaseGasParams(l1_base_fee_wei=50_000_000_000, l1_blob_base_fee_wei=0)
    assert estimate_l1_data_fee_fjord(240, high_no_blob) == (
        estimate_l1_data_fee_fjord(240, low_no_blob) * 10
    )


def test_compute_base_tx_cost_includes_both_l2_and_l1() -> None:
    params = BaseGasParams()
    breakdown = compute_base_tx_cost(l2_gas_used=220_000, params=params, fastlz_size_bytes=240)
    assert breakdown.l2_execution_fee_wei > 0
    assert breakdown.l1_data_fee_wei > 0
    assert breakdown.total_fee_wei == breakdown.l2_execution_fee_wei + breakdown.l1_data_fee_wei


def test_optimal_arb_finds_profitable_dislocation() -> None:
    pool_u = ConcentratedPoolState(
        address="0xuniv3",
        protocol="uniswap_v3",
        sqrt_price_x96=price_to_sqrt_price_x96(3_000.0),
        liquidity=85_000_000_000_000_000,
        fee_pips=500,
    )
    # Aerodrome is 60 bps higher -> sell WETH on Aerodrome, buy WETH on Uniswap v3
    pool_a = AerodromeV2PoolState(
        address="0xaero",
        reserve0=1_400 * 10**18,
        reserve1=int(1_400 * 3_018.0 * 10**6),
        fee_bps=30,
        is_stable=False,
    )
    opp = find_optimal_two_pool_arb(pool_u, pool_a, BaseGasParams())
    assert opp is not None
    assert opp.is_profitable
    assert opp.direction == "B_to_A"
    assert opp.net_profit_wei > 0
    assert opp.gross_profit_wei > opp.gas_cost.total_fee_wei


def test_optimal_arb_returns_none_when_no_spread() -> None:
    pool_u = ConcentratedPoolState(
        address="0xuniv3",
        protocol="uniswap_v3",
        sqrt_price_x96=price_to_sqrt_price_x96(3_000.0),
        liquidity=85_000_000_000_000_000,
        fee_pips=500,
    )
    pool_a = AerodromeV2PoolState(
        address="0xaero",
        reserve0=1_400 * 10**18,
        reserve1=int(1_400 * 3_000.0 * 10**6),
        fee_bps=30,
        is_stable=False,
    )
    assert find_optimal_two_pool_arb(pool_u, pool_a, BaseGasParams()) is None
