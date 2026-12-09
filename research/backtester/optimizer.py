"""Optimal trade sizing solver for 2-pool DEX-DEX atomic arbitrage."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Protocol

from backtester.gas_model import BaseGasParams, GasCostBreakdown, compute_base_tx_cost


class SwappablePool(Protocol):
    """Protocol implemented by all AMM pool state models."""

    address: str

    def get_amount_out(self, amount_in: int, zero_for_one: bool) -> int: ...


@dataclass(frozen=True)
class ArbitrageOpportunity:
    """Result of evaluating a 2-pool atomic arbitrage opportunity in token0 (WETH) terms."""

    direction: str  # "A_to_B" or "B_to_A"
    buy_pool: str
    sell_pool: str
    optimal_amount_in_wei: int
    intermediate_amount_out: int
    final_amount_out_wei: int
    gross_profit_wei: int
    gas_cost: GasCostBreakdown
    net_profit_wei: int

    @property
    def is_profitable(self) -> bool:
        return self.net_profit_wei > 0


def _round_trip_profit_wei(
    pool_leg1: SwappablePool,
    pool_leg2: SwappablePool,
    amount_in_wei: int,
) -> tuple[int, int, int]:
    """Execute token0 -> token1 on leg1, then token1 -> token0 on leg2."""
    mid = pool_leg1.get_amount_out(amount_in_wei, zero_for_one=True)
    if mid <= 0:
        return 0, 0, -amount_in_wei
    final = pool_leg2.get_amount_out(mid, zero_for_one=False)
    return mid, final, final - amount_in_wei


def find_optimal_two_pool_arb(
    pool_a: SwappablePool,
    pool_b: SwappablePool,
    gas_params: BaseGasParams,
    l2_gas_used: int = 220_000,
    fastlz_size_bytes: int = 240,
    min_amount_in_wei: int = 10**15,  # 0.001 ETH
    max_amount_in_wei: int = 25 * 10**18,  # 25 ETH cap
    min_profit_wei: int = 0,
    iterations: int = 64,
) -> ArbitrageOpportunity | None:
    """Find the optimal input size maximizing net profit across both A->B and B->A directions.

    Uses integer ternary search over the unimodal gross-profit curve for each direction,
    then deducts exact Base OP Stack L2 + L1 gas costs.
    """
    gas_cost = compute_base_tx_cost(
        l2_gas_used=l2_gas_used,
        params=gas_params,
        fastlz_size_bytes=fastlz_size_bytes,
    )

    best: ArbitrageOpportunity | None = None

    for direction, leg1, leg2 in (
        ("A_to_B", pool_a, pool_b),
        ("B_to_A", pool_b, pool_a),
    ):
        lo = min_amount_in_wei
        hi = max_amount_in_wei

        for _ in range(iterations):
            if hi - lo <= 2:
                break
            m1 = lo + (hi - lo) // 3
            m2 = hi - (hi - lo) // 3
            _, _, p1 = _round_trip_profit_wei(leg1, leg2, m1)
            _, _, p2 = _round_trip_profit_wei(leg1, leg2, m2)
            if p1 < p2:
                lo = m1
            else:
                hi = m2

        opt_in = (lo + hi) // 2
        mid, final, gross_profit = _round_trip_profit_wei(leg1, leg2, opt_in)
        net_profit = gross_profit - gas_cost.total_fee_wei

        if net_profit > min_profit_wei and (best is None or net_profit > best.net_profit_wei):
            best = ArbitrageOpportunity(
                direction=direction,
                buy_pool=leg1.address,
                sell_pool=leg2.address,
                optimal_amount_in_wei=opt_in,
                intermediate_amount_out=mid,
                final_amount_out_wei=final,
                gross_profit_wei=gross_profit,
                gas_cost=gas_cost,
                net_profit_wei=net_profit,
            )

    return best
