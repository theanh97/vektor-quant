"""Integration tests for Cryo command builder and Polars + DuckDB backtesting engine."""

from __future__ import annotations

from pathlib import Path

import polars as pl

from backtester.amm_math import price_to_sqrt_price_x96
from backtester.engine import generate_synthetic_base_snapshots, run_backtest
from extractors.base_cryo import CryoExtractionConfig, build_cryo_commands
from extractors.constants import (
    AERODROME_V2_WETH_USDC_VOLATILE_BASE,
    TOPIC0_AERO_V2_SYNC,
    TOPIC0_UNIV3_SWAP,
    UNISWAP_V3_WETH_USDC_500_BASE,
)
from extractors.log_decoder import (
    decode_aero_v2_sync_data,
    decode_cryo_logs_to_snapshots,
    decode_univ3_swap_data,
)


def test_build_cryo_commands_structure(tmp_path: Path) -> None:
    cfg = CryoExtractionConfig(
        rpc_url="https://mainnet.base.org",
        start_block=22_000_000,
        end_block=22_010_000,
        output_dir=tmp_path,
    )
    cmds = build_cryo_commands(cfg)
    assert len(cmds) == 2
    assert cmds[0][:2] == ["cryo", "blocks"]
    assert cmds[1][:2] == ["cryo", "logs"]
    assert "22000000:22010000" in cmds[0]
    assert "--topic0" in cmds[1]


def test_polars_duckdb_backtest_pipeline(tmp_path: Path) -> None:
    generate_synthetic_base_snapshots(tmp_path, num_blocks=600, seed=123)
    summary, trades_df = run_backtest(tmp_path, min_profit_wei=10**14)

    assert summary.total_blocks == 600
    assert summary.profitable_blocks > 0
    assert summary.total_net_profit_eth > 0
    assert summary.total_l1_data_fee_eth > 0
    assert summary.total_l2_gas_eth > 0
    assert trades_df.height == summary.profitable_blocks


def _encode_uint256(val: int) -> bytes:
    return val.to_bytes(32, byteorder="big", signed=False)


def _encode_int256(val: int) -> bytes:
    return val.to_bytes(32, byteorder="big", signed=True)


def test_cryo_abi_log_decoder_and_alignment(tmp_path: Path) -> None:
    sqrt_p = price_to_sqrt_price_x96(3_000.0)
    liq = 85_000_000_000_000_000
    tick = -196_250
    swap_data = (
        _encode_int256(-10**18)
        + _encode_int256(3_000 * 10**6)
        + _encode_uint256(sqrt_p)
        + _encode_uint256(liq)
        + _encode_int256(tick)
    )
    dec_sqrt_p, dec_liq, dec_tick = decode_univ3_swap_data("0x" + swap_data.hex())
    assert (dec_sqrt_p, dec_liq, dec_tick) == (sqrt_p, liq, tick)

    r0 = 1_400 * 10**18
    r1 = int(1_400 * 3_020.0 * 10**6)
    sync_data = _encode_uint256(r0) + _encode_uint256(r1)
    assert decode_aero_v2_sync_data("0x" + sync_data.hex()) == (r0, r1)

    logs_dir = tmp_path / "raw" / "logs"
    logs_dir.mkdir(parents=True)
    pl.DataFrame(
        [
            {
                "block_number": 22_000_001,
                "log_index": 1,
                "address": UNISWAP_V3_WETH_USDC_500_BASE.lower(),
                "topic0": TOPIC0_UNIV3_SWAP,
                "data": "0x" + swap_data.hex(),
            },
            {
                "block_number": 22_000_001,
                "log_index": 2,
                "address": AERODROME_V2_WETH_USDC_VOLATILE_BASE.lower(),
                "topic0": TOPIC0_AERO_V2_SYNC,
                "data": "0x" + sync_data.hex(),
            },
            {
                "block_number": 22_000_003,
                "log_index": 1,
                "address": UNISWAP_V3_WETH_USDC_500_BASE.lower(),
                "topic0": TOPIC0_UNIV3_SWAP,
                "data": "0x" + swap_data.hex(),
            },
            {
                "block_number": 22_000_003,
                "log_index": 2,
                "address": AERODROME_V2_WETH_USDC_VOLATILE_BASE.lower(),
                "topic0": TOPIC0_AERO_V2_SYNC,
                "data": "0x" + sync_data.hex(),
            },
        ]
    ).write_parquet(logs_dir / "base_logs_sample.parquet")

    decoded_dir = tmp_path / "decoded"
    counts = decode_cryo_logs_to_snapshots(tmp_path / "raw", decoded_dir)
    assert counts["univ3"] == 3
    assert counts["aero_v2"] == 3

    summary, _ = run_backtest(decoded_dir, min_profit_wei=10**14)
    assert summary.total_blocks == 3
    assert summary.profitable_blocks == 3
