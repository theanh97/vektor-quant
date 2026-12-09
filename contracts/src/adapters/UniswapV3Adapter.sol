// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {IUniswapV3Pool} from "../interfaces/IUniswapV3Pool.sol";

/// @title UniswapV3Adapter
/// @notice Execution helpers shared by Uniswap v3 and Aerodrome Slipstream CL pools.
library UniswapV3Adapter {
    /// @dev TickMath.MIN_SQRT_RATIO + 1
    uint160 internal constant MIN_SQRT_RATIO_PLUS_ONE = 4295128740;
    /// @dev TickMath.MAX_SQRT_RATIO - 1
    uint160 internal constant MAX_SQRT_RATIO_MINUS_ONE =
        1461446703485210103287273052203988822378723970341;

    /// @notice Execute an exact-input swap on a Uniswap v3 or Aerodrome Slipstream CL pool.
    /// @dev Caller must handle `uniswapV3SwapCallback` to pay `tokenIn` to `pool`.
    function swapExactIn(
        address pool,
        bool zeroForOne,
        uint256 amountIn,
        bytes memory callbackData
    ) internal returns (uint256 amountOut) {
        uint160 sqrtPriceLimitX96 =
            zeroForOne ? MIN_SQRT_RATIO_PLUS_ONE : MAX_SQRT_RATIO_MINUS_ONE;

        (int256 amount0Delta, int256 amount1Delta) = IUniswapV3Pool(pool).swap(
            address(this),
            zeroForOne,
            int256(amountIn),
            sqrtPriceLimitX96,
            callbackData
        );

        int256 rawOut = zeroForOne ? -amount1Delta : -amount0Delta;
        require(rawOut > 0, "V3_ZERO_OUT");
        amountOut = uint256(rawOut);
    }
}
