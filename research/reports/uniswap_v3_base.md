# Technical Report: Uniswap v3 on Base (OP Stack)

* **Protocol:** Uniswap v3 (Concentrated Liquidity AMM)
* **Network:** Base Mainnet (`chainId = 8453`)
* **Primary Factory:** `0x33128a8fC17869897dcE68Ed026d694621f6FDfD`
* **Flagship Pool (WETH/USDC 0.05%):** `0xd0b53D9277642d899DF5C87A3966A349A798F224`

---

## 1. Mathematical Pricing Model

Uniswap v3 concentrates liquidity $L$ within discrete price intervals $[P_a, P_b]$. Within an active tick range where liquidity $L$ is constant, the pool obeys the virtual reserve invariant:

$$\left(x + \frac{L}{\sqrt{P_b}}\right)\left(y + L\sqrt{P_a}\right) = L^2$$

State is stored on-chain in Q64.96 fixed-point format via `sqrtPriceX96` $= \lfloor \sqrt{P} \cdot 2^{96} \rfloor$.

### Exact Single-Range Swap Equations
Let $f \in \{100, 500, 3000, 10000\}$ denote the fee tier in pips (denominator $10^6$), and $\Delta x_{\text{eff}} = \lfloor \Delta x \cdot (10^6 - f) / 10^6 \rfloor$:

* **Token0 $\to$ Token1 (`zeroForOne = true`, price moves down):**
  $$\sqrt{P_{\text{next}}} = \frac{L \cdot 2^{96} \cdot \sqrt{P}}{L \cdot 2^{96} + \Delta x_{\text{eff}} \cdot \sqrt{P}}, \qquad \Delta y = \frac{L \cdot (\sqrt{P} - \sqrt{P_{\text{next}}})}{2^{96}}$$
* **Token1 $\to$ Token0 (`zeroForOne = false`, price moves up):**
  $$\sqrt{P_{\text{next}}} = \sqrt{P} + \frac{\Delta y_{\text{eff}} \cdot 2^{96}}{L}, \qquad \Delta x = \frac{L \cdot 2^{96} \cdot (\sqrt{P_{\text{next}}} - \sqrt{P})}{\sqrt{P_{\text{next}}} \cdot \sqrt{P}}$$

When a swap crosses an initialized tick boundary, $L$ is updated by `liquidityNet` and the calculation continues iteratively in the next tick range.

---

## 2. Flash Swap Callback Mechanics

Uniswap v3 enables zero-principal atomic arbitrage through optimistic swaps (`pool.swap(...)`) before transferring input tokens:

1. `VektorExecutor` calls `IUniswapV3Pool(pool).swap(recipient, zeroForOne, amountSpecified, sqrtPriceLimitX96, data)`.
2. The pool transfers the output tokens optimistically to `recipient` and invokes:
   ```solidity
   function uniswapV3SwapCallback(int256 amount0Delta, int256 amount1Delta, bytes calldata data) external;
   ```
3. Inside `uniswapV3SwapCallback`, `VektorExecutor` executes the opposing leg on Aerodrome (or another DEX), verifies that the final output covers the owed `amountDelta` plus `MinProfitThreshold`, and transfers the owed token back to `msg.sender`.
4. If the final pool balance check fails, the entire transaction reverts atomically.

---

## 3. Smart Contract & Integration Risk Analysis

| Risk Vector | Impact | Mitigation in Vektor |
| :--- | :--- | :--- |
| **Unauthorized Callback Invocation** | An attacker calls `uniswapV3SwapCallback` directly to drain residual tokens from `VektorExecutor`. | Strictly verify `msg.sender == computePoolAddress(FACTORY, token0, token1, fee)` using the canonical `POOL_INIT_CODE_HASH` (or maintain an owner-approved pool registry). |
| **Tick-Crossing Gas Spikes** | Large trades crossing many sparse ticks consume unpredictable L2 gas. | Always simulate full calldata execution inside local `revm` against current block `CacheDB` before submission. |
| **Fee-on-Transfer / Rebasing Tokens** | Actual received balance is lower than `amountDelta`, causing unexpected reverts or accounting drift. | Enforced by `discovery` Token Safety Filter via simulated buy/sell checks in `revm`. |
| **OP Stack L1 Data Fee Volatility** | L1 blob/base fee spikes can turn narrow-spread trades unprofitable despite positive L2 PnL. | Query Base `GasPriceOracle` (`0x420000000000000000000000000000000000000F`) inside `simulator` and deduct both L2 execution fee and L1 Fjord data fee. |

---

## 4. Backtest Methodology & Verification

The Phase 1 research pipeline (`research/backtester/`) validates Uniswap v3 $\leftrightarrow$ Aerodrome v2 atomic arbitrage using:
* **Data Alignment:** DuckDB SQL joins block-level Uniswap v3 `sqrtPriceX96` / `liquidity` snapshots with Aerodrome pool reserves.
* **Optimal Trade Sizing:** Integer ternary search over the unimodal gross-profit curve (`find_optimal_two_pool_arb`).
* **Net Profitability Guard:** Deducts Base L2 execution gas (`~220,000` gas for packed Yul 2-hop execution) plus OP Stack Fjord L1 Data Fee (`~240` FastLZ bytes).

Run locally via:
```bash
python -m backtester.runner --synthetic --blocks 5000
```
For live 30-day Base Mainnet backtesting, extract historical Parquet datasets using `python -m extractors.base_cryo --start-block <START> --end-block <END>` against a Base archive RPC and pass `--data-dir <PATH>` to the runner.
