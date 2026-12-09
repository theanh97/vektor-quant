# Technical Report: Aerodrome Finance on Base (OP Stack)

* **Protocol:** Aerodrome v2 Classic (ve(3,3) Volatile & Stable) & Aerodrome Slipstream (Concentrated Liquidity)
* **Network:** Base Mainnet (`chainId = 8453`)
* **v2 Classic Factory:** `0x420DD381b31aEf6683db6B902084cB0FFECe40Da`
* **Slipstream CL Factory:** `0x5e7BB104d84c7CB9B682AaC2F3d509f5F406809A`
* **Flagship Pools (WETH/USDC):**
  * v2 Volatile: `0xcDAC0d6c6C59727a65F87123615835054f8D7c56`
  * Slipstream CL: `0xb2cc224c1c9feE385f8ad6a55b4d94E92359DC59`

---

## 1. Mathematical Pricing Models

Aerodrome dominates liquidity on Base across three distinct pool invariants:

### 1.1. Aerodrome v2 Volatile Pools
Standard constant-product invariant $x \cdot y = k$ with pool-specific fee $f_{\text{bps}}$ (typically $30\text{ bps} = 0.30\%$, configurable per pool by governance):

$$\Delta y = \frac{y \cdot \Delta x_{\text{eff}}}{x + \Delta x_{\text{eff}}}, \qquad \Delta x_{\text{eff}} = \left\lfloor \frac{\Delta x \cdot (10000 - f_{\text{bps}})}{10000} \right\rfloor$$

### 1.2. Aerodrome v2 Stable Pools
Solidly/Velodrome invariant designed for correlated pairs (e.g., USDC/USDbC, WETH/cbETH), with reserves normalized to $10^{18}$ precision:

$$x^3 y + x y^3 \ge k$$

Given post-fee input $\Delta x_{\text{eff}}$ (normalized to $10^{18}$), the new reserve $y'$ is solved via Newton-Raphson iteration on $f(x_0, y) = x_0^3 y + x_0 y^3 - k = 0$ using derivative $f'(y) = x_0^3 + 3 x_0 y^2$, then scaled back to `token1` decimals.

### 1.3. Aerodrome Slipstream (Concentrated Liquidity)
Forked from Uniswap v3 with tick-spacing-keyed pools (e.g., `tickSpacing = 100` for WETH/USDC) and dynamic fee governance. Swap equations match Uniswap v3's Q64.96 concentrated liquidity math, using `CLPool` callback `uniswapV3SwapCallback`.

---

## 2. Flash Swap & Callback Mechanics

* **Aerodrome v2 Classic:** Supports optimistic swaps via `IPool(pool).swap(amount0Out, amount1Out, to, data)`. When `data.length > 0`, the pool transfers output tokens first and invokes:
  ```solidity
  function hook(address sender, uint256 amount0, uint256 amount1, bytes calldata data) external;
  ```
  Note the interface difference from Uniswap v2 (`uniswapV2Call` vs Aerodrome's `hook`). Additionally, Aerodrome v2 separates fees into a dedicated `PoolFees` contract; input tokens must be transferred directly to the pool before `swap()` returns.
* **Aerodrome Slipstream CL:** Uses the standard `uniswapV3SwapCallback(int256 amount0Delta, int256 amount1Delta, bytes calldata data)` interface, allowing shared adapter logic with Uniswap v3 while validating against the Slipstream `CLFactory`.

---

## 3. Smart Contract & Integration Risk Analysis

| Risk Vector | Impact | Mitigation in Vektor |
| :--- | :--- | :--- |
| **Dynamic Pool Fees** | Aerodrome governance can modify pool fees (`getFee(pool, stable)`), invalidating hardcoded fee assumptions. | Read fee dynamically from `PoolFactory.getFee` on pool discovery and refresh periodically on `SetCustomFee` events. |
| **Stable Curve Precision & Convergence** | Extreme reserve imbalance on stable pools can cause rounding discrepancies or slow convergence. | Match Solidity `_get_y` integer arithmetic 1:1 in Python/Rust and confirm exact output in `revm` before broadcasting. |
| **Unauthorized `hook` Callback** | Malicious caller invokes `VektorExecutor.hook(...)` directly. | Validate `msg.sender` against `AERODROME_V2_FACTORY.isPool(msg.sender)` or an internal allowlist + transient storage (`tload`/`tstore`) execution lock. |
| **Volatile vs Stable Pool Misclassification** | Routing a stable pair with `xy=k` math produces large quoting errors. | Persist `is_stable` flag per pool in `State Manager` and enforce separate quoting paths. |

---

## 4. Arbitrage Structural Edge on Base

Aerodrome's ve(3,3) emission incentives attract deep retail and DAO liquidity, frequently creating temporary price lags relative to Uniswap v3 (and between Aerodrome v2 Classic and Aerodrome Slipstream) during volatile ETH/USDC moves. Combining Uniswap v3's 0.05% tier with Aerodrome Slipstream (0.01%–0.05%) and Aerodrome v2 (0.30%) yields recurring atomic arbitrage opportunities once spreads exceed combined pool fees plus Base L1+L2 gas (~$0.003–$0.02 per transaction under normal L1 blob conditions).
