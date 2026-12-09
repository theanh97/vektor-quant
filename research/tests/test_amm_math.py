"""Unit tests for Uniswap v3, Aerodrome v2 Volatile, and Aerodrome v2 Stable AMM math."""

from __future__ import annotations

import pytest

from backtester.amm_math import (
    AerodromeV2PoolState,
    ConcentratedPoolState,
    price_to_sqrt_price_x96,
)


def test_concentrated_pool_spot_price_roundtrip() -> None:
    target_price = 3_125.50
    sqrt_p = price_to_sqrt_price_x96(target_price, decimals0=18, decimals1=6)
    pool = ConcentratedPoolState(
        address="0xuniv3",
        protocol="uniswap_v3",
        sqrt_price_x96=sqrt_p,
        liquidity=50_000_000_000_000_000,
        fee_pips=500,
    )
    assert pool.spot_price_token1_per_token0() == pytest.approx(target_price, rel=1e-6)


def test_concentrated_pool_swap_directions_and_fee_impact() -> None:
    pool = ConcentratedPoolState(
        address="0xuniv3",
        protocol="uniswap_v3",
        sqrt_price_x96=price_to_sqrt_price_x96(3_000.0, decimals0=18, decimals1=6),
        liquidity=100_000_000_000_000_000,
        fee_pips=500,  # 0.05%
    )
    # Sell 1 WETH -> should receive slightly under 3,000 USDC (fee + price impact)
    usdc_out = pool.get_amount_out(10**18, zero_for_one=True)
    assert 2_900 * 10**6 < usdc_out < 3_000 * 10**6

    # Buy back WETH with received USDC -> round-trip must lose at least ~2x fee
    weth_back = pool.get_amount_out(usdc_out, zero_for_one=False)
    assert 0 < weth_back < 10**18


def test_aerodrome_v2_volatile_constant_product() -> None:
    pool = AerodromeV2PoolState(
        address="0xaero_v2",
        reserve0=1_000 * 10**18,
        reserve1=3_000_000 * 10**6,
        fee_bps=30,
        is_stable=False,
    )
    assert pool.spot_price_token1_per_token0() == pytest.approx(3_000.0, rel=1e-9)

    usdc_out = pool.get_amount_out(10**18, zero_for_one=True)
    # 1 ETH into 1000 ETH pool with 0.3% fee -> ~2988 USDC
    assert 2_980 * 10**6 < usdc_out < 2_992 * 10**6


def test_aerodrome_v2_stable_curve_low_slippage_near_peg() -> None:
    # Balanced 10M USDC / 10M USDbC stable pool (both 6 decimals)
    pool = AerodromeV2PoolState(
        address="0xaero_stable",
        reserve0=10_000_000 * 10**6,
        reserve1=10_000_000 * 10**6,
        fee_bps=5,  # 0.05%
        is_stable=True,
        decimals0=6,
        decimals1=6,
    )
    assert pool.spot_price_token1_per_token0() == pytest.approx(1.0, rel=1e-6)

    # Swapping 100,000 USDC (1% of pool) on stable curve should have minimal slippage
    out = pool.get_amount_out(100_000 * 10**6, zero_for_one=True)
    assert 99_900 * 10**6 < out < 99_960 * 10**6
