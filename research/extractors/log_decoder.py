"""Decode raw Cryo Parquet DEX logs (Uniswap v3, Aerodrome Slipstream CL, Aerodrome v2)."""

from __future__ import annotations

import argparse
from pathlib import Path

import polars as pl

from backtester.amm_math import Q96
from extractors.constants import (
    AERODROME_SLIPSTREAM_WETH_USDC_100_BASE,
    AERODROME_V2_WETH_USDC_VOLATILE_BASE,
    TOPIC0_AERO_V2_SYNC,
    TOPIC0_UNIV3_SWAP,
    UNISWAP_V3_WETH_USDC_500_BASE,
)


def _to_bytes(value: str | bytes) -> bytes:
    if isinstance(value, bytes):
        return value
    cleaned = value[2:] if value.startswith("0x") else value
    return bytes.fromhex(cleaned)


def _normalize_hex(value: str | bytes) -> str:
    if isinstance(value, bytes):
        return "0x" + value.hex().lower()
    lowered = value.lower()
    return lowered if lowered.startswith("0x") else "0x" + lowered


def decode_univ3_swap_data(data: str | bytes) -> tuple[int, int, int]:
    """Decode (sqrtPriceX96, liquidity, tick) from Uniswap v3 / Slipstream Swap event data.

    Layout (5 x 32-byte ABI words):
      [0:32]    int256  amount0
      [32:64]   int256  amount1
      [64:96]   uint160 sqrtPriceX96
      [96:128]  uint128 liquidity
      [128:160] int24   tick (sign-extended to int256)
    """
    raw = _to_bytes(data)
    if len(raw) < 160:
        raise ValueError(f"Expected >= 160 bytes for Uniswap v3 Swap data, got {len(raw)}")
    sqrt_price_x96 = int.from_bytes(raw[64:96], byteorder="big", signed=False)
    liquidity = int.from_bytes(raw[96:128], byteorder="big", signed=False)
    tick = int.from_bytes(raw[128:160], byteorder="big", signed=True)
    return sqrt_price_x96, liquidity, tick


def decode_aero_v2_sync_data(data: str | bytes) -> tuple[int, int]:
    """Decode (reserve0, reserve1) from Aerodrome v2 Sync event non-indexed data.

    Layout (2 x 32-byte ABI words):
      [0:32]  uint256 reserve0
      [32:64] uint256 reserve1
    """
    raw = _to_bytes(data)
    if len(raw) < 64:
        raise ValueError(f"Expected >= 64 bytes for Aerodrome v2 Sync data, got {len(raw)}")
    reserve0 = int.from_bytes(raw[0:32], byteorder="big", signed=False)
    reserve1 = int.from_bytes(raw[32:64], byteorder="big", signed=False)
    return reserve0, reserve1


def _collapse_last_per_block(events: list[dict[str, object]]) -> pl.DataFrame:
    return (
        pl.DataFrame(events)
        .sort(["block_number", "log_index"])
        .group_by("block_number", maintain_order=True)
        .last()
        .drop("log_index")
    )


def _align_to_grid(df: pl.DataFrame, block_grid: pl.DataFrame) -> pl.DataFrame:
    return (
        block_grid.join(df, on="block_number", how="left")
        .sort("block_number")
        .with_columns(pl.all().exclude("block_number").forward_fill())
        .drop_nulls()
    )


def decode_cryo_logs_to_snapshots(
    raw_dir: Path,
    output_dir: Path,
    univ3_pool: str = UNISWAP_V3_WETH_USDC_500_BASE,
    aero_cl_pool: str = AERODROME_SLIPSTREAM_WETH_USDC_100_BASE,
    aero_v2_pool: str = AERODROME_V2_WETH_USDC_VOLATILE_BASE,
    univ3_fee_pips: int = 500,
    aero_cl_fee_pips: int = 123,
    aero_v2_fee_bps: int = 30,
    decimals0: int = 18,
    decimals1: int = 6,
) -> dict[str, int]:
    """Decode Cryo logs Parquet files into aligned per-block pool snapshots.

    Supports Uniswap v3 <-> Aerodrome Slipstream CL and Uniswap v3 <-> Aerodrome v2.
    Returns a dict of written row counts per snapshot file.
    """
    logs_dir = raw_dir / "logs"
    log_files = sorted(logs_dir.glob("*.parquet"))
    if not log_files:
        raise FileNotFoundError(f"No Parquet log files found in {logs_dir}")

    logs_df = pl.concat([pl.read_parquet(f) for f in log_files], how="vertical_relaxed")
    if logs_df.is_empty():
        raise ValueError(f"Cryo log files in {logs_dir} contain 0 rows.")

    univ3_target = univ3_pool.lower()
    aero_cl_target = aero_cl_pool.lower()
    aero_v2_target = aero_v2_pool.lower()
    topic_cl_swap = TOPIC0_UNIV3_SWAP.lower()
    topic_v2_sync = TOPIC0_AERO_V2_SYNC.lower()

    univ3_events: list[dict[str, object]] = []
    aero_cl_events: list[dict[str, object]] = []
    aero_v2_events: list[dict[str, object]] = []
    scale = 10 ** (decimals0 - decimals1)

    for row in logs_df.iter_rows(named=True):
        addr = _normalize_hex(row["address"])
        topic0 = _normalize_hex(row["topic0"])
        block_num = int(row["block_number"])
        log_idx = int(row["log_index"])

        if addr == univ3_target and topic0 == topic_cl_swap:
            sqrt_p, liq, tick = decode_univ3_swap_data(row["data"])
            spot_usd = ((sqrt_p / Q96) ** 2) * scale
            univ3_events.append(
                {
                    "block_number": block_num,
                    "log_index": log_idx,
                    "pool_address": univ3_pool,
                    "sqrt_price_x96": str(sqrt_p),
                    "liquidity": str(liq),
                    "tick": tick,
                    "fee_pips": univ3_fee_pips,
                    "spot_price_usd": spot_usd,
                }
            )
        elif addr == aero_cl_target and topic0 == topic_cl_swap:
            sqrt_p, liq, tick = decode_univ3_swap_data(row["data"])
            spot_usd = ((sqrt_p / Q96) ** 2) * scale
            aero_cl_events.append(
                {
                    "block_number": block_num,
                    "log_index": log_idx,
                    "pool_address": aero_cl_pool,
                    "sqrt_price_x96": str(sqrt_p),
                    "liquidity": str(liq),
                    "tick": tick,
                    "fee_pips": aero_cl_fee_pips,
                    "spot_price_usd": spot_usd,
                }
            )
        elif addr == aero_v2_target and topic0 == topic_v2_sync:
            r0, r1 = decode_aero_v2_sync_data(row["data"])
            if r0 > 0 and r1 > 0:
                spot_usd = (r1 / r0) * scale
                aero_v2_events.append(
                    {
                        "block_number": block_num,
                        "log_index": log_idx,
                        "pool_address": aero_v2_pool,
                        "reserve0": str(r0),
                        "reserve1": str(r1),
                        "fee_bps": aero_v2_fee_bps,
                        "is_stable": False,
                        "spot_price_usd": spot_usd,
                    }
                )

    if not univ3_events or (not aero_cl_events and not aero_v2_events):
        raise ValueError(
            f"Insufficient decoded events: univ3={len(univ3_events)}, "
            f"aero_cl={len(aero_cl_events)}, aero_v2={len(aero_v2_events)}"
        )

    univ3_raw = _collapse_last_per_block(univ3_events)
    counterparty_frames: dict[str, pl.DataFrame] = {}
    if aero_cl_events:
        counterparty_frames["aero_cl"] = _collapse_last_per_block(aero_cl_events)
    if aero_v2_events:
        counterparty_frames["aero_v2"] = _collapse_last_per_block(aero_v2_events)

    all_frames = [univ3_raw, *counterparty_frames.values()]
    min_block = max(int(df["block_number"].min()) for df in all_frames)  # type: ignore[arg-type]
    max_block = min(int(df["block_number"].max()) for df in all_frames)  # type: ignore[arg-type]
    block_grid = pl.DataFrame({"block_number": list(range(min_block, max_block + 1))})

    output_dir.mkdir(parents=True, exist_ok=True)
    counts: dict[str, int] = {}

    univ3_aligned = _align_to_grid(univ3_raw, block_grid)
    univ3_aligned.write_parquet(output_dir / "univ3_snapshots.parquet")
    counts["univ3"] = univ3_aligned.height

    for name, raw_df in counterparty_frames.items():
        aligned = _align_to_grid(raw_df, block_grid)
        aligned.write_parquet(output_dir / f"{name}_snapshots.parquet")
        counts[name] = aligned.height

    return counts


def main() -> None:
    parser = argparse.ArgumentParser(
        description="Decode Cryo Base Mainnet logs into aligned DEX snapshots for backtesting."
    )
    parser.add_argument(
        "--raw-dir",
        type=Path,
        default=Path("data/base_raw"),
        help="Directory containing Cryo output (expects <raw-dir>/logs/*.parquet).",
    )
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=Path("data/base_decoded"),
        help="Destination directory for decoded snapshot Parquet files.",
    )
    args = parser.parse_args()

    counts = decode_cryo_logs_to_snapshots(
        raw_dir=args.raw_dir,
        output_dir=args.output_dir,
    )
    summary_str = ", ".join(f"{k}={v:,}" for k, v in counts.items())
    print(f"Decoded snapshots saved to {args.output_dir}: {summary_str}")


if __name__ == "__main__":
    main()
