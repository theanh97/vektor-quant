"""Exact integer AMM mathematical models for Uniswap v3, Aerodrome v2, and Aerodrome Slipstream."""

from __future__ import annotations

import math
from dataclasses import dataclass

Q96 = 1 << 96
FEE_PIPS_DENOM = 1_000_000
FEE_BPS_DENOM = 10_000
E18 = 10**18


@dataclass(frozen=True)
class ConcentratedPoolState:
    """State snapshot for a Uniswap v3 or Aerodrome Slipstream concentrated liquidity pool."""

    address: str
    protocol: str  # "uniswap_v3" | "aerodrome_cl"
    sqrt_price_x96: int
    liquidity: int
    fee_pips: int  # e.g., 500 = 0.05%, 100 = 0.01%, 3000 = 0.30%
    decimals0: int = 18  # e.g., WETH
    decimals1: int = 6  # e.g., USDC

    def spot_price_token1_per_token0(self) -> float:
        """Human-readable price of 1 token0 expressed in token1 (e.g., USDC per WETH)."""
        raw_ratio = (self.sqrt_price_x96 / Q96) ** 2
        return raw_ratio * (10 ** (self.decimals0 - self.decimals1))

    def get_amount_out(self, amount_in: int, zero_for_one: bool) -> int:
        """Compute exact output amount within the active liquidity range (integer math)."""
        if amount_in <= 0 or self.liquidity <= 0 or self.sqrt_price_x96 <= 0:
            return 0

        amount_in_after_fee = (amount_in * (FEE_PIPS_DENOM - self.fee_pips)) // FEE_PIPS_DENOM
        if amount_in_after_fee <= 0:
            return 0

        liq = self.liquidity
        sqrt_p = self.sqrt_price_x96

        if zero_for_one:
            # token0 -> token1: sqrtP decreases
            # sqrtP_next = (L * Q96 * sqrtP) / (L * Q96 + dx * sqrtP)
            numerator = liq * Q96 * sqrt_p
            denominator = liq * Q96 + amount_in_after_fee * sqrt_p
            sqrt_p_next = (numerator + denominator - 1) // denominator  # round up for safety
            if sqrt_p_next >= sqrt_p:
                return 0
            return (liq * (sqrt_p - sqrt_p_next)) // Q96

        # token1 -> token0: sqrtP increases
        # sqrtP_next = sqrtP + (dy * Q96) / L
        delta_sqrt_p = (amount_in_after_fee * Q96) // liq
        sqrt_p_next = sqrt_p + delta_sqrt_p
        if sqrt_p_next <= sqrt_p:
            return 0
        # dx = L * Q96 * (sqrtP_next - sqrtP) / (sqrtP_next * sqrtP)
        return (liq * Q96 * (sqrt_p_next - sqrt_p)) // (sqrt_p_next * sqrt_p)


@dataclass(frozen=True)
class AerodromeV2PoolState:
    """State snapshot for an Aerodrome v2 Classic pool (volatile xy=k or stable x^3y+xy^3=k)."""

    address: str
    reserve0: int
    reserve1: int
    fee_bps: int  # e.g., 30 = 0.30% volatile, 5 = 0.05% stable
    is_stable: bool = False
    decimals0: int = 18
    decimals1: int = 6

    def spot_price_token1_per_token0(self) -> float:
        """Human-readable marginal price of 1 token0 expressed in token1."""
        if self.reserve0 <= 0 or self.reserve1 <= 0:
            return 0.0
        if not self.is_stable:
            raw_ratio = self.reserve1 / self.reserve0
            return raw_ratio * (10 ** (self.decimals0 - self.decimals1))

        # Marginal price for stable curve f(x, y) = x^3 y + x y^3 = k:
        # dy/dx = -(3 x^2 y + y^3) / (x^3 + 3 x y^2)
        x = self.reserve0 / (10**self.decimals0)
        y = self.reserve1 / (10**self.decimals1)
        return (3.0 * x * x * y + y**3) / (x**3 + 3.0 * x * y * y)

    def get_amount_out(self, amount_in: int, zero_for_one: bool) -> int:
        """Compute exact output amount for Aerodrome v2 volatile or stable pool."""
        if amount_in <= 0 or self.reserve0 <= 0 or self.reserve1 <= 0:
            return 0

        amount_in_after_fee = (amount_in * (FEE_BPS_DENOM - self.fee_bps)) // FEE_BPS_DENOM
        if amount_in_after_fee <= 0:
            return 0

        if not self.is_stable:
            r_in, r_out = (
                (self.reserve0, self.reserve1)
                if zero_for_one
                else (self.reserve1, self.reserve0)
            )
            return (r_out * amount_in_after_fee) // (r_in + amount_in_after_fee)

        return self._get_amount_out_stable(amount_in_after_fee, zero_for_one)

    def _get_amount_out_stable(self, amount_in_after_fee: int, zero_for_one: bool) -> int:
        dec0 = 10**self.decimals0
        dec1 = 10**self.decimals1
        x0 = (self.reserve0 * E18) // dec0
        y0 = (self.reserve1 * E18) // dec1
        k = _stable_k(x0, y0)

        if zero_for_one:
            dx = (amount_in_after_fee * E18) // dec0
            y_new = _stable_get_y(x0 + dx, k, y0)
            if y_new >= y0:
                return 0
            return ((y0 - y_new) * dec1) // E18

        dy = (amount_in_after_fee * E18) // dec1
        x_new = _stable_get_y(y0 + dy, k, x0)
        if x_new >= x0:
            return 0
        return ((x0 - x_new) * dec0) // E18


def _stable_k(x: int, y: int) -> int:
    """Compute Solidly/Aerodrome stable invariant k = x^3 y + x y^3 (scaled to 1e18)."""
    a = (x * y) // E18
    b = (x * x) // E18 + (y * y) // E18
    return (a * b) // E18


def _stable_f(x0: int, y: int) -> int:
    a = (x0 * ((y * y) // E18)) // E18
    b = (a * y) // E18
    c = ((((x0 * x0) // E18) * x0) // E18 * y) // E18
    return b + c


def _stable_d(x0: int, y: int) -> int:
    return (3 * x0 * ((y * y) // E18)) // E18 + ((((x0 * x0) // E18) * x0) // E18)


def _stable_get_y(x0: int, xy: int, y: int) -> int:
    """Newton-Raphson solver matching Aerodrome Pool._get_y."""
    for _ in range(255):
        k = _stable_f(x0, y)
        d = _stable_d(x0, y)
        if d == 0:
            return 0
        if k < xy:
            dy = ((xy - k) * E18) // d
            if dy == 0:
                if _stable_f(x0, y + 1) >= xy:
                    return y + 1
                dy = 1
            y_next = y + dy
        else:
            dy = ((k - xy) * E18) // d
            if dy == 0:
                if _stable_f(x0, y - 1) <= xy:
                    return y
                dy = 1
            y_next = y - dy
        if abs(y_next - y) <= 1:
            return y_next
        y = y_next
    return y


def price_to_sqrt_price_x96(
    price_token1_per_token0: float,
    decimals0: int = 18,
    decimals1: int = 6,
) -> int:
    """Convert human-readable price (e.g., 3000 USDC/WETH) to Uniswap v3 sqrtPriceX96."""
    raw_price = price_token1_per_token0 / (10 ** (decimals0 - decimals1))
    return int(math.sqrt(raw_price) * Q96)
