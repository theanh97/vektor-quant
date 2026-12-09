# Vektor Quant — Unified Monorepo Command Runner
# Install just: https://github.com/casey/just

set dotenv-load := true
set windows-shell := ["powershell.exe", "-NoLogo", "-Command"]

default:
    @just --list

# ==============================================================================
# Phase 1: Research & Data (Python + uv + Cryo + Polars/DuckDB)
# ==============================================================================

# Sync Python research environment with uv
[working-directory: 'research']
research-sync:
    uv sync --all-extras

# Run research unit tests
[working-directory: 'research']
research-test:
    uv run pytest -v

# Run research linter & formatter check
[working-directory: 'research']
research-lint:
    uv run ruff check .

# Extract historical Base logs/blocks using Cryo
[working-directory: 'research']
research-extract start_block end_block:
    uv run python -m extractors.base_cryo --start-block {{start_block}} --end-block {{end_block}}

# Decode raw Cryo Parquet logs into aligned block snapshots
[working-directory: 'research']
research-decode raw_dir="data/base_raw" output_dir="data/base_decoded":
    uv run python -m extractors.log_decoder --raw-dir {{raw_dir}} --output-dir {{output_dir}}

# Run the DEX-DEX atomic arbitrage backtest report
[working-directory: 'research']
research-backtest data_dir="data/sample":
    uv run python -m backtester.runner --data-dir {{data_dir}}

# Run synthetic Base WETH/USDC backtest (offline verification)
[working-directory: 'research']
research-backtest-synthetic blocks="5000":
    uv run python -m backtester.runner --synthetic --blocks {{blocks}}

# ==============================================================================
# Phase 2: Smart Contracts (Foundry / Solidity / Yul)
# ==============================================================================

[working-directory: 'contracts']
contracts-build:
    forge build

[working-directory: 'contracts']
contracts-test:
    forge test --no-match-path test/fork/* -vvv

[working-directory: 'contracts']
contracts-test-fork rpc_url="https://base-rpc.publicnode.com":
    forge test --match-path test/fork/BaseMainnetFork.t.sol --fork-url {{rpc_url}} -vvv

[working-directory: 'contracts']
contracts-snapshot:
    forge snapshot --no-match-path test/fork/* --check

# Static security analysis (Slither + Aderyn)
[working-directory: 'contracts']
security-check:
    slither src/ --fail-high
    aderyn .

# ==============================================================================
# Phase 3: Off-chain Engine (Rust Workspace)
# ==============================================================================

# Compile Solidity contracts and regenerate Rust Alloy bindings
[working-directory: 'engine']
sync-abi: contracts-build
    cargo check -p vektor-common

[working-directory: 'engine']
engine-build:
    cargo build --workspace --release

[working-directory: 'engine']
engine-test:
    cargo test --workspace

[working-directory: 'engine']
engine-lint:
    cargo clippy --workspace --all-targets -- -D warnings

# End-to-end Base fork verification on Anvil
test-e2e:
    @echo "Starting Base Mainnet fork E2E verification (implemented in Phase 3)..."

# ==============================================================================
# Phase 4: Operator Admin UI & Infrastructure
# ==============================================================================

[working-directory: 'web']
web-dev:
    npm run dev

[working-directory: 'web']
web-build:
    npm run build

[working-directory: 'infra']
infra-up:
    docker compose up -d

[working-directory: 'infra']
infra-down:
    docker compose down
