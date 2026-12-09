"""Cryo CLI wrapper for extracting Base Mainnet blocks, transactions, and DEX logs to Parquet."""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
from dataclasses import dataclass
from pathlib import Path

from dotenv import load_dotenv

from extractors.constants import (
    DEFAULT_WATCHED_POOLS,
    TOPIC0_AERO_V2_SWAP,
    TOPIC0_AERO_V2_SYNC,
    TOPIC0_UNIV3_SWAP,
)


@dataclass(frozen=True)
class CryoExtractionConfig:
    """Configuration for a Cryo extraction job targeting Base Mainnet."""

    rpc_url: str
    start_block: int
    end_block: int
    output_dir: Path
    chunk_size: int = 10_000
    max_concurrent_requests: int = 8
    requests_per_second: int = 12

    def validate(self) -> None:
        if self.start_block < 0 or self.end_block <= self.start_block:
            raise ValueError(
                f"Invalid block range: start_block={self.start_block}, end_block={self.end_block}"
            )
        if not self.rpc_url:
            raise ValueError("BASE_RPC_URL must be set to run Cryo extraction.")


def build_cryo_commands(
    config: CryoExtractionConfig,
    pool_addresses: list[str] | None = None,
) -> list[list[str]]:
    """Construct Cryo CLI commands for blocks and DEX Swap/Sync logs."""
    config.validate()
    pools = pool_addresses or list(DEFAULT_WATCHED_POOLS.values())
    block_range = f"{config.start_block}:{config.end_block}"

    base_flags = [
        "--rpc",
        config.rpc_url,
        "--blocks",
        block_range,
        "--chunk-size",
        str(config.chunk_size),
        "--max-concurrent-requests",
        str(config.max_concurrent_requests),
        "--requests-per-second",
        str(config.requests_per_second),
        "--compression",
        "lz4",
        "--hex",
    ]

    blocks_cmd = [
        "cryo",
        "blocks",
        "--output-dir",
        str(config.output_dir / "blocks"),
        *base_flags,
    ]

    logs_cmd = [
        "cryo",
        "logs",
        "--contract",
        *pools,
        "--topic0",
        TOPIC0_UNIV3_SWAP,
        TOPIC0_AERO_V2_SWAP,
        TOPIC0_AERO_V2_SYNC,
        "--inner-request-size",
        str(min(config.chunk_size, 500)),
        "--output-dir",
        str(config.output_dir / "logs"),
        *base_flags,
    ]

    return [blocks_cmd, logs_cmd]


def run_extraction(
    config: CryoExtractionConfig,
    dry_run: bool = False,
    logs_only: bool = False,
) -> list[list[str]]:
    """Execute Cryo commands or return commands when dry_run=True."""
    commands = build_cryo_commands(config)
    if logs_only:
        commands = [commands[1]]
    if dry_run:
        return commands

    if shutil.which("cryo") is None:
        raise RuntimeError(
            "Cryo binary not found in PATH. Install with: cargo install cryo_cli"
        )

    if not logs_only:
        (config.output_dir / "blocks").mkdir(parents=True, exist_ok=True)
    (config.output_dir / "logs").mkdir(parents=True, exist_ok=True)

    for cmd in commands:
        subprocess.run(cmd, check=True)
    return commands


def main() -> None:
    load_dotenv()
    parser = argparse.ArgumentParser(
        description="Extract Base Mainnet blocks and Uniswap v3 / Aerodrome logs via Cryo."
    )
    parser.add_argument("--start-block", type=int, required=True, help="Inclusive start block.")
    parser.add_argument("--end-block", type=int, required=True, help="Exclusive end block.")
    parser.add_argument(
        "--rpc-url",
        type=str,
        default=os.getenv("BASE_RPC_URL", "https://mainnet.base.org"),
        help="Base Mainnet archive RPC URL.",
    )
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=Path(os.getenv("CRYO_DATA_DIR", "data/base_raw")),
        help="Destination directory for Parquet output.",
    )
    parser.add_argument("--chunk-size", type=int, default=10_000)
    parser.add_argument(
        "--rps",
        type=int,
        default=int(os.getenv("CRYO_REQUESTS_PER_SECOND", "12")),
        help="Max RPC requests per second.",
    )
    parser.add_argument(
        "--max-concurrent",
        type=int,
        default=int(os.getenv("CRYO_MAX_CONCURRENT_REQUESTS", "8")),
        help="Max concurrent RPC requests.",
    )
    parser.add_argument(
        "--logs-only",
        action="store_true",
        help="Only extract DEX logs (skip per-block header extraction).",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Print generated Cryo commands without executing them.",
    )
    args = parser.parse_args()

    cfg = CryoExtractionConfig(
        rpc_url=args.rpc_url,
        start_block=args.start_block,
        end_block=args.end_block,
        output_dir=args.output_dir,
        chunk_size=args.chunk_size,
        max_concurrent_requests=args.max_concurrent,
        requests_per_second=args.rps,
    )

    commands = run_extraction(cfg, dry_run=args.dry_run, logs_only=args.logs_only)
    for cmd in commands:
        print(" ".join(cmd))


if __name__ == "__main__":
    main()
