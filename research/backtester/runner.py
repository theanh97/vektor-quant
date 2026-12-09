"""CLI entry point for running Vektor DEX-DEX atomic arbitrage backtests."""

from __future__ import annotations

import argparse
from pathlib import Path

from backtester.engine import generate_synthetic_base_snapshots, run_backtest
from backtester.gas_model import BaseGasParams


def main() -> None:
    parser = argparse.ArgumentParser(
        description="Run Vektor Polars/DuckDB backtest on Base Uniswap v3 <-> Aerodrome data."
    )
    parser.add_argument(
        "--data-dir",
        type=Path,
        default=Path("data/sample"),
        help="Directory containing univ3_snapshots.parquet and aero_v2_snapshots.parquet.",
    )
    parser.add_argument(
        "--synthetic",
        action="store_true",
        help="Generate synthetic Base snapshots into --data-dir before running the backtest.",
    )
    parser.add_argument("--blocks", type=int, default=5_000, help="Number of synthetic blocks.")
    parser.add_argument(
        "--min-profit-eth",
        type=float,
        default=0.0005,
        help="Minimum net profit threshold in ETH.",
    )
    args = parser.parse_args()

    if args.synthetic:
        generate_synthetic_base_snapshots(args.data_dir, num_blocks=args.blocks)

    summary, trades_df = run_backtest(
        data_dir=args.data_dir,
        gas_params=BaseGasParams(),
        min_profit_wei=int(args.min_profit_eth * 1e18),
    )

    print("=== Vektor Base Atomic Arbitrage Backtest Summary ===")
    print(f"Total Blocks Analyzed  : {summary.total_blocks:,}")
    print(f"Profitable Blocks      : {summary.profitable_blocks:,} ({summary.hit_rate_pct:.2f}%)")
    print(f"Total Gross Profit     : {summary.total_gross_profit_eth:.6f} ETH")
    print(f"Total L2 Execution Fee : {summary.total_l2_gas_eth:.6f} ETH")
    print(f"Total L1 Data Fee      : {summary.total_l1_data_fee_eth:.6f} ETH")
    print(
        f"Total Net Profit       : {summary.total_net_profit_eth:.6f} ETH "
        f"(${summary.total_net_profit_usd:,.2f})"
    )
    print(f"Median Net Profit/Tx   : {summary.median_net_profit_eth:.6f} ETH")
    print(f"P95 Net Profit/Tx      : {summary.p95_net_profit_eth:.6f} ETH")
    print(f"Median Optimal Size    : {summary.median_optimal_size_eth:.4f} ETH")

    if trades_df.height > 0:
        out_path = args.data_dir / "backtest_trades.parquet"
        trades_df.write_parquet(out_path)
        print(f"Saved detailed trade log to: {out_path}")


if __name__ == "__main__":
    main()
