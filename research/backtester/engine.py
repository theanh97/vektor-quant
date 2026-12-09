"""Polars + DuckDB backtesting engine for Base DEX-DEX atomic arbitrage."""

from __future__ import annotations

import math
import random
from dataclasses import dataclass
from pathlib import Path

import duckdb
import polars as pl

from backtester.amm_math import (
    AerodromeV2PoolState,
    ConcentratedPoolState,
    price_to_sqrt_price_x96,
)
from backtester.gas_model import BaseGasParams
from backtester.optimizer import find_optimal_two_pool_arb
from extractors.constants import (
    AERODROME_V2_WETH_USDC_VOLATILE_BASE,
    UNISWAP_V3_WETH_USDC_500_BASE,
)


@dataclass(frozen=True)
class BacktestSummary:
    """Aggregated performance metrics from a backtest run."""

    total_blocks: int
    profitable_blocks: int
    hit_rate_pct: float
    total_gross_profit_eth: float
    total_l2_gas_eth: float
    total_l1_data_fee_eth: float
    total_net_profit_eth: float
    total_net_profit_usd: float
    median_net_profit_eth: float
    p95_net_profit_eth: float
    median_optimal_size_eth: float


def generate_synthetic_base_snapshots(
    output_dir: Path,
    num_blocks: int = 5_000,
    seed: int = 42,
    base_eth_price_usd: float = 3_000.0,
) -> Path:
    """Generate realistic Base WETH/USDC Uniswap v3 and Aerodrome v2 Parquet snapshots.

    Models block-by-block ETH price diffusion with realistic liquidity-fragmentation
    dislocations (retail flow shocks on one venue before arbitrageurs close the spread).
    """
    rng = random.Random(seed)
    output_dir.mkdir(parents=True, exist_ok=True)

    start_block = 22_000_000
    price = base_eth_price_usd
    univ3_rows: list[dict[str, object]] = []
    aero_rows: list[dict[str, object]] = []

    # Representative Base pool liquidity scales
    univ3_liquidity = 85_000_000_000_000_000  # ~8.5e16 active CL liquidity
    aero_weth_reserve_eth = 1_400.0

    for i in range(num_blocks):
        block = start_block + i
        # Small geometric random walk (~2s block time)
        price *= math.exp(rng.gauss(0.0, 0.00045))

        # Occasional localized price dislocation between venues (spread shock)
        shock_bps = 0.0
        if rng.random() < 0.08:
            shock_bps = rng.choice([-1.0, 1.0]) * rng.uniform(12.0, 65.0)

        univ3_price = price
        aero_price = price * (1.0 + shock_bps / 10_000.0)

        univ3_sqrt_p = price_to_sqrt_price_x96(univ3_price, decimals0=18, decimals1=6)
        aero_r0 = int(aero_weth_reserve_eth * 10**18)
        aero_r1 = int(aero_weth_reserve_eth * aero_price * 10**6)

        univ3_rows.append(
            {
                "block_number": block,
                "pool_address": UNISWAP_V3_WETH_USDC_500_BASE,
                "sqrt_price_x96": str(univ3_sqrt_p),
                "liquidity": str(univ3_liquidity),
                "fee_pips": 500,
                "spot_price_usd": univ3_price,
            }
        )
        aero_rows.append(
            {
                "block_number": block,
                "pool_address": AERODROME_V2_WETH_USDC_VOLATILE_BASE,
                "reserve0": str(aero_r0),
                "reserve1": str(aero_r1),
                "fee_bps": 30,
                "is_stable": False,
                "spot_price_usd": aero_price,
            }
        )

    pl.DataFrame(univ3_rows).write_parquet(output_dir / "univ3_snapshots.parquet")
    pl.DataFrame(aero_rows).write_parquet(output_dir / "aero_v2_snapshots.parquet")
    return output_dir


def run_backtest(
    data_dir: Path,
    gas_params: BaseGasParams | None = None,
    min_profit_wei: int = 5 * 10**14,  # 0.0005 ETH
) -> tuple[BacktestSummary, pl.DataFrame]:
    """Align snapshots in DuckDB, optimize atomic arbitrage per block, and summarize in Polars.

    Automatically pairs univ3_snapshots.parquet with aero_cl_snapshots.parquet (Aerodrome
    Slipstream CL) if present, otherwise falls back to aero_v2_snapshots.parquet.
    """
    params = gas_params or BaseGasParams()
    univ3_path = data_dir / "univ3_snapshots.parquet"
    aero_cl_path = data_dir / "aero_cl_snapshots.parquet"
    aero_v2_path = data_dir / "aero_v2_snapshots.parquet"

    if not univ3_path.exists():
        raise FileNotFoundError(f"Expected univ3_snapshots.parquet in {data_dir}")

    use_aero_cl = aero_cl_path.exists()
    if not use_aero_cl and not aero_v2_path.exists():
        raise FileNotFoundError(
            f"Expected aero_cl_snapshots.parquet or aero_v2_snapshots.parquet in {data_dir}"
        )

    con = duckdb.connect(database=":memory:")
    if use_aero_cl:
        cursor = con.execute(
            f"""
            SELECT
                u.block_number,
                u.pool_address AS univ3_pool,
                u.sqrt_price_x96 AS u_sqrt_price_x96,
                u.liquidity AS u_liquidity,
                u.fee_pips AS u_fee_pips,
                u.spot_price_usd AS eth_price_usd,
                a.pool_address AS aero_pool,
                a.sqrt_price_x96 AS a_sqrt_price_x96,
                a.liquidity AS a_liquidity,
                a.fee_pips AS a_fee_pips,
                ABS(u.spot_price_usd - a.spot_price_usd) / u.spot_price_usd * 10000.0 AS spread_bps
            FROM read_parquet('{univ3_path.as_posix()}') u
            INNER JOIN read_parquet('{aero_cl_path.as_posix()}') a
                ON u.block_number = a.block_number
            ORDER BY u.block_number ASC
            """
        )
        min_spread_filter_bps = 5.0
    else:
        cursor = con.execute(
            f"""
            SELECT
                u.block_number,
                u.pool_address AS univ3_pool,
                u.sqrt_price_x96 AS u_sqrt_price_x96,
                u.liquidity AS u_liquidity,
                u.fee_pips AS u_fee_pips,
                u.spot_price_usd AS eth_price_usd,
                a.pool_address AS aero_pool,
                a.reserve0,
                a.reserve1,
                a.fee_bps,
                a.is_stable,
                ABS(u.spot_price_usd - a.spot_price_usd) / u.spot_price_usd * 10000.0 AS spread_bps
            FROM read_parquet('{univ3_path.as_posix()}') u
            INNER JOIN read_parquet('{aero_v2_path.as_posix()}') a
                ON u.block_number = a.block_number
            ORDER BY u.block_number ASC
            """
        )
        min_spread_filter_bps = 30.0

    columns = [desc[0] for desc in cursor.description]
    aligned_df = pl.DataFrame(cursor.fetchall(), schema=columns, orient="row")
    con.close()

    total_blocks = aligned_df.height
    candidates = aligned_df.filter(pl.col("spread_bps") > min_spread_filter_bps)

    trades: list[dict[str, object]] = []
    for row in candidates.iter_rows(named=True):
        pool_u = ConcentratedPoolState(
            address=row["univ3_pool"],
            protocol="uniswap_v3",
            sqrt_price_x96=int(row["u_sqrt_price_x96"]),
            liquidity=int(row["u_liquidity"]),
            fee_pips=int(row["u_fee_pips"]),
        )
        if use_aero_cl:
            pool_a: ConcentratedPoolState | AerodromeV2PoolState = ConcentratedPoolState(
                address=row["aero_pool"],
                protocol="aerodrome_cl",
                sqrt_price_x96=int(row["a_sqrt_price_x96"]),
                liquidity=int(row["a_liquidity"]),
                fee_pips=int(row["a_fee_pips"]),
            )
        else:
            pool_a = AerodromeV2PoolState(
                address=row["aero_pool"],
                reserve0=int(row["reserve0"]),
                reserve1=int(row["reserve1"]),
                fee_bps=int(row["fee_bps"]),
                is_stable=bool(row["is_stable"]),
            )

        opp = find_optimal_two_pool_arb(
            pool_a=pool_u,
            pool_b=pool_a,
            gas_params=params,
            min_profit_wei=min_profit_wei,
        )
        if opp is not None:
            eth_usd = float(row["eth_price_usd"])
            net_eth = opp.net_profit_wei / 1e18
            trades.append(
                {
                    "block_number": row["block_number"],
                    "direction": opp.direction,
                    "spread_bps": float(row["spread_bps"]),
                    "optimal_size_eth": opp.optimal_amount_in_wei / 1e18,
                    "gross_profit_eth": opp.gross_profit_wei / 1e18,
                    "l2_gas_eth": opp.gas_cost.l2_execution_fee_wei / 1e18,
                    "l1_data_fee_eth": opp.gas_cost.l1_data_fee_wei / 1e18,
                    "net_profit_eth": net_eth,
                    "net_profit_usd": net_eth * eth_usd,
                }
            )

    if not trades:
        empty_df = pl.DataFrame(
            schema={
                "block_number": pl.Int64,
                "direction": pl.Utf8,
                "spread_bps": pl.Float64,
                "optimal_size_eth": pl.Float64,
                "gross_profit_eth": pl.Float64,
                "l2_gas_eth": pl.Float64,
                "l1_data_fee_eth": pl.Float64,
                "net_profit_eth": pl.Float64,
                "net_profit_usd": pl.Float64,
            }
        )
        return (
            BacktestSummary(
                total_blocks=total_blocks,
                profitable_blocks=0,
                hit_rate_pct=0.0,
                total_gross_profit_eth=0.0,
                total_l2_gas_eth=0.0,
                total_l1_data_fee_eth=0.0,
                total_net_profit_eth=0.0,
                total_net_profit_usd=0.0,
                median_net_profit_eth=0.0,
                p95_net_profit_eth=0.0,
                median_optimal_size_eth=0.0,
            ),
            empty_df,
        )

    trades_df = pl.DataFrame(trades)
    profitable_blocks = trades_df.height

    summary = BacktestSummary(
        total_blocks=total_blocks,
        profitable_blocks=profitable_blocks,
        hit_rate_pct=(profitable_blocks / total_blocks * 100.0) if total_blocks else 0.0,
        total_gross_profit_eth=float(trades_df["gross_profit_eth"].sum()),
        total_l2_gas_eth=float(trades_df["l2_gas_eth"].sum()),
        total_l1_data_fee_eth=float(trades_df["l1_data_fee_eth"].sum()),
        total_net_profit_eth=float(trades_df["net_profit_eth"].sum()),
        total_net_profit_usd=float(trades_df["net_profit_usd"].sum()),
        median_net_profit_eth=float(trades_df["net_profit_eth"].median() or 0.0),
        p95_net_profit_eth=float(trades_df["net_profit_eth"].quantile(0.95) or 0.0),
        median_optimal_size_eth=float(trades_df["optimal_size_eth"].median() or 0.0),
    )
    return summary, trades_df
