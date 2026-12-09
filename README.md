# Vektor Quant

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](./LICENSE)
[![Network: Base L2](https://img.shields.io/badge/Network-Base%20OP%20Stack-0052FF.svg)](https://base.org)
[![Solidity 0.8.28](https://img.shields.io/badge/Solidity-0.8.28%20%2B%20Yul-363636.svg)](https://soliditylang.org)
[![Rust](https://img.shields.io/badge/Rust-Engine-orange.svg)](https://www.rust-lang.org)
[![Python 3.12](https://img.shields.io/badge/Python-3.12%20%2B%20Polars%2FDuckDB-3776AB.svg)](https://www.python.org)
[![Next.js 15](https://img.shields.io/badge/Next.js-15%20Admin%20UI-black.svg)](https://nextjs.org)

**Vektor** is an open-source reference architecture and core implementation of an on-chain quantitative trading and active market-making infrastructure targeting **Base (OP Stack Layer 2)**.

Built as a unified polyglot monorepo (**Python + Solidity/Yul + Rust + Next.js/TypeScript**), Vektor separates ultra-low-latency execution from observability and operator controls while enforcing strict on-chain capital safety guarantees.

> [!WARNING]
> **Disclaimer & Audit Notice:** This repository is provided for **educational, research, and engineering reference purposes only**. The smart contracts (`VektorExecutor.sol`, `VektorVault.sol`) have **not undergone an independent third-party security audit**. Nothing in this repository constitutes financial advice. Use on mainnet with real capital is strictly at your own risk.

### Implementation Scope & Transparency

* **Fully Implemented & Verified:** Exact integer AMM & Base OP Stack Fjord L1+L2 gas models, Cryo extractor & ABI log decoder, Polars/DuckDB backtester, `VektorExecutor.sol` & `VektorVault.sol` (passing unit, fuzz, and live Base Mainnet fork tests), Rust workspace with Foundry Single-Source-of-Truth `alloy::sol!` bindings, parallel `revm` + `rayon` simulation, 2-hop/3-hop optimal trade sizing, Active MM & Delta-Neutral Hedging math, multi-layer Circuit Breaker, Axum Control Plane REST/WS API, Prometheus `/metrics`, 2-way Telegram command router, and Next.js Operator Admin UI.
* **Pluggable Live Infrastructure Connectors:** Live `op-reth` IPC socket streaming, AWS KMS signing, live PostgreSQL/QuestDB network sinks, and live CEX/Perp order execution are structured behind modular boundaries and Shadow Mode defaults so operators can plug in their own RPC endpoints, node infrastructure, and secret management.

---

## Core Capabilities

1. **Data-Driven Quant Research (`research/`):** Exact integer AMM pricing models (Uniswap v3, Aerodrome Slipstream CL, Aerodrome v2 Volatile & Stable), Base OP Stack Fjord L1+L2 gas modeling, optimal trade sizing, Cryo historical Parquet extraction/decoding, and Polars + DuckDB backtesting.
2. **Zero-Principal-Risk On-Chain Core (`contracts/`):** Gas-optimized `VektorExecutor.sol` using Yul packed route decoding (62 bytes/hop) and EIP-1153 transient storage (`tload`/`tstore`) callback guards for atomic flash swaps across Uniswap v3, Aerodrome Slipstream CL, and Aerodrome v2, plus an isolated `VektorVault.sol` for active LP custody.
3. **Sub-50ms Rust Execution Engine (`engine/`):** Lock-free `DashMap` pool state, `op-reth` IPC ingestion with chain reorg detection & Backup RPC failover, Token Safety Filter (honeypot/fee-on-transfer rejection), parallel `revm` + `rayon` simulation, multi-layer Circuit Breaker, and 2-hop / 3-hop optimal sizing + Active Market-Making & Delta-Neutral Hedging.
4. **Operator Control Plane & Admin UI (`web/` + `control-plane`):** Axum REST/WebSocket API with Bearer token authentication, zero-restart `ArcSwap` hot configuration, Global Kill Switch, Prometheus `/metrics`, 2-way Telegram command router, and a Next.js Operator Admin Dashboard.
5. **Full Observability & Storage (`infra/`):** Docker Compose stack with PostgreSQL (trade history, simulation-vs-actual attribution, operator audit logs), QuestDB (high-frequency time-series ILP), Prometheus, Grafana, and `op-reth` Base node reference config.

---

## System Architecture

```text
                       +-------------------------------------------+
                       |           Base Network (OP Stack)         |
                       |  [op-reth + op-node]  <--Failover--> [RPC]|
                       +---------------------+---------------------+
                                             |
                       IPC Socket (Blocks,   |    Sequencer / Private RPC
                       Logs, Reorg Signals)  |    (Signed Txs, Speed-up/Cancel)
                                             v                       ^
+============================================+=======================+================+
|                         VEKTOR RUST ENGINE (vektor-bin)                             |
|                                                                                     |
|  [HOT PATH - Sub-50ms, Lock-Free, Zero Blocking I/O]                                |
|  +------------------+   +--------------------+   +-------------------------------+  |
|  |    Collector     |-->|   State Manager    |-->|   Strategy & Sizing Engine    |  |
|  | (IPC/Reorg/Sync) |   | (DashMap + Token   |   | (2-hop / 3-hop Arb, Optimal   |  |
|  +------------------+   |  Safety Filter)    |   |  Size, Active MM & Hedging)   |  |
|                         +--------------------+   +---------------+---------------+  |
|                                                                  |                  |
|                                                                  v                  |
|  +------------------+   +--------------------+   +-------------------------------+  |
|  |     Executor     |<--|    Risk Manager    |<--|        Local Simulator        |  |
|  | (Nonce/EIP-1559/ |   | (Circuit Breaker & |   |   (revm + rayon + Base Fjord  |  |
|  |  Tx Lifecycle)   |   |  ArcSwap Guard)    |   |    L1 Data Fee Oracle)        |  |
|  +--------+---------+   +--------------------+   +-------------------------------+  |
|           |                        ^                             |                  |
|           | (Async Channels)       | (Hot Config / Kill Switch)  | (Async Events)   |
|  ---------|------------------------|-----------------------------|----------------  |
|  [COLD & CONTROL PATH]             |                             v                  |
|  +---------------------------------+---------------------------------------------+  |
|  |  Control Plane API (axum REST/WS)  |  Accounting Writer  |  Metrics Exporter  |  |
|  +----------------+-------------------+----------+----------+---------+----------+  |
+===================|==============================|====================|=============+
                    |                              |                    |
        +-----------+-----------+                  v                    v
        v                       v           +--------------+    +---------------+
+---------------+     +------------------+  | PostgreSQL & |    |  Prometheus   |
| Admin Web UI  |     | Telegram Bot     |  |   QuestDB    |    |  & Grafana    |
| (Next.js)     |     | (2-Way Cmds)     |  +--------------+    +---------------+
+---------------+     +------------------+
        |
        v (On-Chain Execution)
+-------------------------------------------------------------------------------------+
|                            ON-CHAIN SMART CONTRACTS                                 |
|   VektorExecutor.sol (Atomic Flash Arb | Yul)  |  VektorVault.sol (Active LP Vault) |
+-------------------------------------------------------------------------------------+
```

### Core Engineering Invariants

**OP Stack Net Profit Guard:** Every arbitrage opportunity must strictly satisfy the net profit condition after deducting both Base L2 execution gas and OP Stack Fjord L1 Data Fee:

$$\Delta \text{Balance} - \big(\text{L2GasUsed} \times \text{EffectiveGasPrice} + \text{L1DataFee}_{\text{Fjord}}\big) > \text{MinProfitThreshold}$$

* **Hot Path / Cold Path Isolation:** The execution path never performs blocking database writes or HTTP calls. All accounting, metrics, and WebSocket feeds are dispatched asynchronously via bounded channels.
* **Single Source of Truth ABIs:** `contracts/out/*.json` generated by Foundry (`forge build`) is directly compiled into type-safe Rust bindings via `alloy_sol_types::sol!` in `engine/crates/common`.
* **Capital & Role Segregation:** `VektorExecutor` holds zero idle principal (using flash swaps); `VektorVault` isolates LP capital so the automated `rebalancer` hot wallet can only rebalance positions back into the vault and can never withdraw funds. Only the Safe Multisig `owner` can withdraw profits or pause contracts.

---

## Tech Stack

| Layer | Technology | Role |
| :--- | :--- | :--- |
| **Blockchain Node** | `op-reth` + `op-node` + Backup RPC | Sub-millisecond IPC block/log ingestion on Base with automatic RPC failover. |
| **Smart Contracts** | Foundry, Solidity `0.8.28`, Yul, Cancun EVM | `VektorExecutor.sol` (atomic flash arb), `VektorVault.sol` (active LP), unit/fuzz/Base fork tests. |
| **Execution Engine** | Rust (`tokio`, `alloy`, `revm`, `rayon`, `dashmap`, `arc-swap`, `axum`) | Sub-50ms parallel EVM simulation, lock-free state, risk engine, and control-plane server. |
| **Data & Research** | Python 3.12, `uv`, `cryo`, `polars`, `duckdb` | Base Mainnet Parquet extraction, ABI log decoding, AMM & Fjord gas modeling, backtesting. |
| **Operator UI** | Next.js 15, React 19, TypeScript, Tailwind CSS | Internal control plane dashboard (Kill Switch, Hot Config, live WS feed, audit trail). |
| **Storage & Monitoring** | PostgreSQL 16, QuestDB, Prometheus, Grafana | Trade/audit persistence, high-frequency metrics, dashboards, and 2-way Telegram alerts. |
| **Command Runner** | `just` (`justfile`) | Cross-platform monorepo build, lint, test, ABI sync, and deployment commands. |

---

## Repository Structure

```text
vektor-quant/
├── .github/workflows/ci.yml      # 4-job CI: research, contracts, engine, web
├── justfile                      # Unified command runner (Windows PowerShell & Unix)
├── .env.example                  # Environment configuration template
│
├── research/                     # [Module 1] Data Extraction, AMM Math & Backtesting
│   ├── pyproject.toml            # Python 3.12 + uv dependency manifest
│   ├── extractors/
│   │   ├── constants.py          # Canonical Base tokens, DEX factories/pools, Topic0 hashes
│   │   ├── base_cryo.py          # Cryo CLI wrapper (blocks & DEX logs -> Parquet)
│   │   └── log_decoder.py        # ABI decoder (UniV3/Slipstream Swap & Aero v2 Sync)
│   ├── backtester/
│   │   ├── amm_math.py           # Exact integer Q64.96 CL, Aero v2 volatile & stable math
│   │   ├── gas_model.py          # Base OP Stack Fjord L1 Data Fee + L2 Execution Fee
│   │   ├── optimizer.py          # Integer ternary search optimal trade sizing solver
│   │   ├── engine.py             # DuckDB alignment + Polars PnL aggregation
│   │   └── runner.py             # CLI backtest runner (real Parquet & synthetic modes)
│   ├── notebooks/                # Interactive AMM & gas sensitivity analysis
│   ├── reports/                  # Technical reports (uniswap_v3_base.md, aerodrome_base.md)
│   └── tests/                    # Pytest unit & integration suite
│
├── contracts/                    # [Module 2] On-Chain Core (Foundry / Solidity / Yul)
│   ├── foundry.toml              # Solc 0.8.28, Cancun EVM, optimizer 1M runs, via_ir
│   ├── .gas-snapshot             # Baseline gas snapshot for regression checks
│   ├── src/
│   │   ├── VektorExecutor.sol    # Atomic flash-swap & funded multi-hop arbitrage executor
│   │   ├── VektorVault.sol       # Isolated active LP custody vault (Phase 5)
│   │   ├── adapters/             # UniswapV3Adapter (UniV3/Slipstream), AerodromeV2Adapter
│   │   ├── libraries/            # PackedRouteLib (Yul 62B/hop + safeTransfer), TransientLock
│   │   └── interfaces/           # IERC20, IUniswapV3Pool, IAerodromeV2Pool, IOPGasPriceOracle, NPM
│   ├── script/                   # DeployVektorExecutor.s.sol
│   └── test/                     # unit/, fuzz/, fork/ (live Base Mainnet fork), mocks/
│
├── engine/                       # [Module 3] Off-Chain Rust Workspace (11 Crates)
│   ├── Cargo.toml
│   └── crates/
│       ├── common/               # Shared types, 62B route encoder, Fjord gas, Alloy ABI bindings
│       ├── collector/            # Block ingestion, ReorgTracker, IPC -> Backup RPC failover
│       ├── discovery/            # Token Safety Filter (honeypot & fee-on-transfer rejection)
│       ├── state/                # Lock-free DashMap pool state store
│       ├── strategy/             # 2-hop & 3-hop arb, optimal sizing, Active MM & Hedging
│       ├── simulator/            # Parallel revm + rayon local EVM simulation (<50ms)
│       ├── risk/                 # Multi-layer Circuit Breaker, Kill Switch, ArcSwap guard
│       ├── executor/             # NonceManager, EIP-1559 speed-up/cancel, calldata builder
│       ├── accounting/           # Non-blocking async mpsc Cold Path writer & QuestDB ILP
│       ├── control-plane/        # Axum REST/WS API, Bearer auth, /metrics, 2-way Telegram
│       └── vektor-bin/           # Main orchestrator (Shadow self-check & --serve API mode)
│
├── web/                          # [Module 4] Operator Admin UI (Next.js 15 + TypeScript)
│   └── src/
│       ├── app/                  # App Router layout & dashboard page
│       ├── components/           # OperatorDashboard (Kill Switch, Hot Config, WS Feed, Audit)
│       └── lib/api.ts            # Typed REST + WebSocket client
│
└── infra/                        # [Module 5] Observability, Storage & OP Stack Node
    ├── docker-compose.yml        # PostgreSQL 16, QuestDB, Prometheus, Grafana
    ├── op-stack/README.md        # Base op-reth + op-node hardware & startup reference
    ├── postgres/001_init.sql     # opportunities, executions, audit_logs schema
    ├── prometheus/prometheus.yml # Scrape config for vektor-bin & op-reth
    └── grafana/                  # Provisioned datasources & Vektor Overview dashboard
```

---

## Prerequisites

Install the following tools before running all modules:

* **Python 3.12+** & [`uv`](https://docs.astral.sh/uv/)
* [`cryo`](https://github.com/paradigmxyz/cryo) (`cargo install cryo_cli`)
* [`just`](https://github.com/casey/just) (`winget install Casey.Just` or `cargo install just`)
* **Foundry** (`forge`, `anvil`, `cast`) — [`foundryup`](https://book.getfoundry.sh/getting-started/installation)
* **Rust** (`cargo`, `rustc` 1.85+)
* **Node.js 22+** & `npm`
* **Docker** (optional, for local `infra/` stack)

---

## Quick Start & Usage

Copy the environment template first:

```bash
cp .env.example .env
```

### 1. Research & Backtesting (`research/`)

```bash
just research-sync
just research-lint
just research-test

# Run offline synthetic Base WETH/USDC backtest (5,000 blocks)
just research-backtest-synthetic 5000

# Extract real Base Mainnet logs via Cryo, decode ABI hex, and backtest
cd research
uv run python -m extractors.base_cryo \
  --start-block 67942000 --end-block 67945000 \
  --rpc-url https://base-rpc.publicnode.com \
  --chunk-size 1500 --rps 10 --max-concurrent 5 --logs-only
uv run python -m extractors.log_decoder --raw-dir data/base_raw --output-dir data/base_decoded
uv run python -m backtester.runner --data-dir data/base_decoded
```

### 2. Smart Contracts (`contracts/`)

```bash
# Install forge-std once (gitignored)
cd contracts && forge install foundry-rs/forge-std --no-git && cd ..

just contracts-build
just contracts-test          # Unit + Fuzz tests (VektorExecutor & VektorVault)
just contracts-snapshot      # Verify gas snapshot regressions

# Run live Base Mainnet Fork test (induces whale dislocation & executes 0-principal flash arb)
just contracts-test-fork https://base-rpc.publicnode.com
```

### 3. Rust Execution Engine (`engine/`)

> Note: Run `just contracts-build` first so `contracts/out/*.json` exists for `alloy::sol!` ABI compilation.

```bash
just sync-abi
just engine-test
just engine-lint

# Run Shadow Mode end-to-end self-check
cd engine && cargo run -p vektor-bin

# Run Engine with live Control Plane REST/WebSocket API on 127.0.0.1:8080
cd engine && cargo run -p vektor-bin -- --serve
```

### 4. Operator Admin UI (`web/`)

```bash
cd web && npm install && cd ..
just web-dev    # Opens http://localhost:3000 (connects to 127.0.0.1:8080)
just web-build  # Production build verification
```

### 5. Observability Stack (`infra/`)

> [!NOTE]
> Default credentials in `infra/docker-compose.yml` (`vektor_dev`, `vektor_admin_change_me`) and the fallback `dev-operator-token` are strictly for **local development**. Rotate all secrets and bind services exclusively to a private VPN interface before any server deployment.

```bash
just infra-up
# Grafana    : http://127.0.0.1:3001 (admin / vektor_admin_change_me)
# QuestDB    : http://127.0.0.1:9000
# Prometheus : http://127.0.0.1:9090
# PostgreSQL : 127.0.0.1:5432 (vektor / vektor_dev / db: vektor)
```

---

## Control Plane API & 2-Way Telegram Reference

Bind `CONTROL_PLANE_BIND_ADDR` strictly to `127.0.0.1` or a private VPN interface (Tailscale / WireGuard). Mutating endpoints require `Authorization: Bearer <CONTROL_PLANE_JWT_SECRET>`.

| Endpoint | Method | Auth | Purpose |
| :--- | :--- | :--- | :--- |
| `/api/v1/health` | `GET` | Public (VPN) | Chain ID, Shadow/Live mode, Kill Switch & Circuit Breaker status. |
| `/api/v1/config` | `GET` / `PATCH` | `PATCH`: Bearer | Inspect or hot-update `RuntimeConfig` via `ArcSwap` with zero restart. |
| `/api/v1/kill-switch` | `POST` | Bearer | Immediately halt or resume all transaction execution. |
| `/api/v1/circuit-breaker/reset` | `POST` | Bearer | Clear tripped Circuit Breaker after incident investigation. |
| `/api/v1/executions` | `GET` | Public (VPN) | Recent execution & simulation-vs-actual attribution records. |
| `/api/v1/audit-logs` | `GET` | Public (VPN) | Operator action audit trail. |
| `/ws/feed` | `WS` | Public (VPN) | Real-time JSON stream of execution events. |
| `/metrics` | `GET` | Public (VPN) | Prometheus text metrics exposition. |

**2-Way Telegram Commands** (restricted strictly to `TELEGRAM_ALLOWED_CHAT_ID`):
`/status` · `/pause` · `/resume` · `/kill` · `/reset_cb`

---

## Security & Risk Controls

* **EIP-1153 Transient Callback Lock:** `VektorExecutor` authorizes only the active flash-swap pool in transient storage (`tstore`/`tload`), blocking spoofed `uniswapV3SwapCallback` and Aerodrome `hook` calls at minimal gas cost.
* **Multi-Layer Circuit Breaker:** Automatically halts execution upon 3 consecutive on-chain reverts, hourly net loss exceeding budget, node lag `> 500ms`, or persistent simulation-vs-actual PnL drift.
* **Token Safety Filter:** Rejects honeypot and fee-on-transfer tokens before admitting pools into the Hot Path routing graph.
* **Active LP Risk Guard:** `VektorVault` isolates LP capital from arbitrage execution; `DeltaNeutralHedger` computes Perp/CEX short/long adjustments and triggers `EmergencyUnwind` on drawdown breaches.

---

## Implementation Status

| Phase | Scope | Status |
| :--- | :--- | :--- |
| **Phase 1** | Monorepo foundation, Base Cryo extractor & ABI log decoder, AMM/Fjord gas math, Polars/DuckDB backtester, Uniswap v3 & Aerodrome reports | Completed |
| **Phase 2** | `VektorExecutor.sol`, Yul `PackedRouteLib`, EIP-1153 `TransientLock`, DEX adapters, Unit/Fuzz/Live Base Mainnet Fork tests, gas snapshot | Completed |
| **Phase 3** | Rust workspace (`collector`, `discovery`, `state`, `strategy`, `simulator` `revm`+`rayon`, `risk`, `executor`, `accounting`, `vektor-bin`), PostgreSQL schema | Completed |
| **Phase 4** | Axum `control-plane` API, 2-way Telegram router, Next.js Operator Admin UI, Docker Compose observability stack, full 4-job CI | Completed |
| **Phase 5** | `VektorVault.sol` isolated LP custody, 3-hop cyclic arbitrage, volatility-adaptive tick rebalancing & Delta-Neutral Hedging | Completed |

---

## Contributing & Security

Contributions, bug reports, and research improvements are welcome. Before opening a Pull Request, please verify all four modules pass locally:

```bash
just research-lint && just research-test
just contracts-test
just engine-lint && just engine-test
cd web && npm run typecheck && npm run build
```

**Security Reporting:** Please do **not** report smart contract or execution-engine security vulnerabilities through public GitHub issues. Use private security advisories or contact the maintainer directly.

---

## License

This project is licensed under the [MIT License](./LICENSE).
