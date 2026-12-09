# Vektor Quant

**Vektor** is an on-chain quantitative trading and market-making infrastructure targeting **Base (OP Stack Layer 2)**.

## Architecture Overview

This monorepo is organized into five core modules:

| Module | Stack | Purpose |
| :--- | :--- | :--- |
| `research/` | Python 3.12, `uv`, Cryo, Polars, DuckDB | Historical Base data extraction, AMM math modeling, L1+L2 gas modeling, optimal trade sizing, backtesting, and technical reports. |
| `contracts/` | Foundry, Solidity 0.8.28, Yul | Atomic arbitrage executor (`VektorExecutor.sol`), DEX adapters, and Phase 5 LP vault (`VektorVault.sol`). |
| `engine/` | Rust (`tokio`, `alloy`, `revm`, `rayon`, `axum`) | Sub-50ms execution hot path, pool discovery & token safety filter, local EVM simulation, accounting, and control-plane API. |
| `web/` | Next.js, TypeScript, Tailwind CSS | Internal Operator Admin UI (live WebSocket feed, global kill switch, hot config, simulation-vs-actual attribution). |
| `infra/` | `op-reth`, `op-node`, PostgreSQL, QuestDB, Prometheus, Grafana | OP Stack node operations, time-series & accounting storage, observability, and 2-way Telegram alerting. |

## Prerequisites

- **Python 3.12+** & [`uv`](https://docs.astral.sh/uv/) (for `research/`)
- [`cryo`](https://github.com/paradigmxyz/cryo) (for Base historical Parquet extraction)
- [`just`](https://github.com/casey/just) (unified command runner)
- **Foundry** (`forge`, `anvil`, `cast`) — Phase 2+
- **Rust** (`cargo`, `rustc`) — Phase 3+
- **Node.js 22+** — Phase 4+

## Quick Start (Phase 1: Research)

```bash
cp .env.example .env

# Option A: using uv (recommended)
cd research
uv sync
uv run pytest -v
uv run python -m backtester.runner --synthetic

# Option B: using standard Python venv
python -m venv research/.venv
research/.venv/Scripts/activate   # Windows
pip install -e "research[dev]"
pytest research/tests -v
python -m backtester.runner --synthetic
```

## Roadmap

- **Phase 1 (Current):** Monorepo foundation, Base Cryo extractors, AMM & OP Stack L1+L2 gas math, optimal trade sizing, Polars/DuckDB backtester, and Uniswap v3 / Aerodrome technical reports.
- **Phase 2:** On-chain Core (`VektorExecutor.sol`, Yul optimizations, Fuzz/Fork tests, Slither/Aderyn).
- **Phase 3:** Rust Execution Engine (`op-reth`, `revm` `< 50ms`, Pool Safety Filter, Accounting).
- **Phase 4:** Control Plane API, Operator Admin UI, 2-way Telegram Bot, Shadow Mode & Live 72h.
- **Phase 5:** Multi-hop scaling & Active Liquidity Market-Making (`VektorVault.sol` + Delta-Neutral Hedging).
